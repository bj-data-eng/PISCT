# Standalone And Plane Skill Isolation

Recorded 2026-09-06. This is an implementation audit, not another instruction
authority or installed-plugin capability claim. Historical audits remain intact.

## Basis And Outcome

- Original source: `c6fb82fd76ed2577a32447eea022636cfcb398ca`.
- Independent-skill promotion: `f5064269b4ae3db7986f077a8ca2750ca17bb043`.
- Completed topology: `4d1fd495dff24350890f1554317b4c238efb8752`.

The bundle now supports standalone coordination and ordinary worker/reviewer
briefs without a plane. Explicit plane coordination retains its lifecycle and
fixed launch policy; one exact-role adapter adds the plane authority and return
contract to a neutral discipline in the same agent. `workflow` has no forwarding
alias. The standalone host changes only the centralized `Workflow` skill spelling
to `pisct:plane-coordination`; logical guidance, contracts, schemas, and storage
remain unchanged.

The instruction bundle grew 473 words / 2,841 bytes (2.14% / 1.72%). This is not
an across-the-board compression result. Coordinator routes shrink; plane role
routes grow to isolate authority and recovery. Those costs are explicit below.

## Measurement Method

Words are nonempty runs separated by ECMAScript whitespace (`/\s+/u`), after
trimming. Bytes are original UTF-8 file bytes. Counts include raw Markdown,
frontmatter, tables, and examples. Discovery counts are only the raw single-line
`name:` and `description:` fields plus LF; they are a subset of SKILL counts,
not an additional instruction load. UI YAML is measured separately.

No tokenizer was installed or downloaded. These are not token counts, model
costs, or claims about automatic discovery injection. Native binaries, this
audit, repository instructions, dynamic schemas, role packages, command output,
and conversation history are excluded from skill-route costs.

| Inventory | Original files / words / bytes | After promotion | Final |
| --- | ---: | ---: | ---: |
| SKILL.md | 18 / 11,854 / 89,013 | 20 / 13,715 / 102,874 | 21 / 14,278 / 106,567 |
| Markdown references | 14 / 10,260 / 76,555 | 12 / 8,644 / 64,551 | 15 / 8,309 / 61,842 |
| Loaded instruction total | 32 / 22,114 / 165,568 | 32 / 22,359 / 167,425 | 36 / 22,587 / 168,409 |
| UI YAML | 18 / 407 / 3,971 | 20 / 464 / 4,501 | 21 / 563 / 5,288 |
| Discovery subset | 18 / 590 / 4,809 | 20 / 660 / 5,436 | 21 / 756 / 6,133 |

Promotion adds discoverable wrappers and standalone authority language around
two previously shared references. The final stage adds separate coordinator and
adapter entry points, removes `workflow`, neutralizes six disciplines, and splits
shared versus plane-only gates. No role was removed in this tranche. Native
helpers are unchanged: `pisct-commit` 342,448 bytes and `pisct-process` 498,336
bytes. No helper was rebuilt.

### Reproduce Inventory And Route Sums

The following local Node program takes a Git revision, then optionally the exact
resource paths for one route. With no paths it inventories the complete bundle.
It reads committed bytes and does not validate behavior or match policy prose.
Save it to a scratch `.mjs` file and run with already-present Node through the
process wrapper; use the three revisions above and the route definitions below.

```javascript
import {execFileSync} from 'node:child_process';
const [revision, ...route] = process.argv.slice(2);
const git = (...args) => execFileSync('git', args, {encoding: 'utf8'});
const paths = route.length ? [...new Set(route)] :
  git('ls-tree', '-r', '--name-only', revision, 'skills').trim().split('\n');
const size = text => ({
  words: text.trim() ? text.trim().split(/\s+/u).length : 0,
  bytes: Buffer.byteLength(text),
});
const totals = {};
const add = (kind, text) => {
  const value = size(text);
  const prior = totals[kind] ?? {files: 0, words: 0, bytes: 0};
  totals[kind] = {files: prior.files + 1,
    words: prior.words + value.words, bytes: prior.bytes + value.bytes};
};
for (const path of paths) {
  const kind = /\/SKILL\.md$/.test(path) ? 'skills' :
    /\/references\/.*\.md$/.test(path) ? 'references' :
    /\/agents\/openai\.yaml$/.test(path) ? 'ui' : null;
  if (!kind) continue;
  const text = git('show', `${revision}:${path}`);
  add(kind, text);
  if (route.length) add('route', text);
  if (kind === 'skills') {
    const front = text.split(/^---\s*$/m)[1];
    add('discovery', front.split('\n')
      .filter(line => /^(name|description):/.test(line)).join('\n') + '\n');
  }
}
console.log(JSON.stringify(totals, null, 2));
```

## Direct Ownership And Conditional Loads

In this section a skill name means its `skills/<name>/SKILL.md`, not an instruction
to load every named skill. Shared references are substantive owners, not routers.

| Caller | Mandatory or conditionally mandatory direct load | Condition / exclusion |
| --- | --- | --- |
| `coordination` | `invariants` | Engineering work; no service required. |
| `coordination` | `design-and-writing`; its own maintenance, integration, handoff, publication references | Only that work; do not preload children's rubrics. |
| `coordination` | `plane-coordination` | Only an explicitly selected plane mode, never a standalone prerequisite or missing-tool fallback. |
| `plane-coordination` | `invariants`, `design-and-writing` | Engineering or material authoring, respectively; not ordinary navigation. |
| `plane-coordination` | Its planning, implementation, publication, or closure gate | Only the current operation. |
| `plane-coordination` | `plane-protocols/references/role-bindings.md` | Launch preflight before checkout, not all administration. |
| `plane-coordination` | Shared maintenance/integration/handoff references | Direct conditional loads; never the standalone coordinator itself. |
| `plane-protocols` | Role bindings, then one matching discipline | Only executable, consistent assignments. Early return-only/terminal processing does not load the discipline. |
| `plane-protocols` | Its `references/planning-review.md` | Planning reviewer only. No other rubric or coordinator administration. |
| `worker` | `invariants` | All implementation briefs. |
| `worker` | `debugging`, `testing`, `rust-modeling`, `design-and-writing`, `process`, `git-commits` | Cause, behavior, Rust model, authoring, command, or authorized commit work only. |
| Each of the five reviewer skills | `coordination/references/review-protocol.md` | Direct, without loading `coordination/SKILL.md`. |
| Task / holistic review | `testing` | Behavior or test evidence in scope. |
| Review protocol / architectural review | `process` | Authorized command execution only. |
| `invariants` | `rust-modeling`, `testing`, `clippy`, `process` | Their actual technical triggers; no plane dependency. |
| `design-and-writing` | None | Self-contained decisions and writing discipline. |
| `versioning` | `process`, `git-commits` | Authorized commands/commit; no finalization prerequisite. |
| `clippy` | Its policy-maintenance reference; `process` | Policy reference always; process only for commands. Caller owns report destination. |
| `git-commits` | Its commit-convention reference | The convention directly loads `process` for helper execution. |
| `agents-template` | Its repository-guide template; `git-commits` | Template for guide work, commit skill only when authorized. Preserve explicit existing mode. |
| `readme-template` | Its README template | No plane authority or hierarchy. |
| `rust-modeling` | `testing` | Authorized regression evidence only. |
| `testing` | `debugging`, `process` | Unresolved cause/failed correction or commands, respectively. |
| `debugging` | `testing`, `process` | Authorized correction/regression or probes; diagnosis alone grants no writes. |
| `investigation` | `debugging`, `rust-modeling`, `process` | Actual diagnosis, modeling question, or authorized probe. |
| `process` | None | Native lifetime hygiene, not verification selection. |

All fifteen final references have direct substantive callers:

- Coordination owns five: review protocol (five reviewers); maintenance (either
  coordinator); integration (either coordinator); handoff (either coordinator or
  integration); publication (standalone coordinator, integration, plane
  publication gate).
- Plane coordination owns four phase gates. Closure loads publication only when
  project publication becomes the current work; publication directly loads the
  shared publication discipline. Closure loads versioning/commit only when needed.
- Plane protocols owns role bindings (both plane skills) and planning criteria
  (only an assigned planning reviewer). Bindings choose one discipline, not six.
- Clippy, commit, AGENTS, and README each own their one direct reference.

Before, all phase, review, safety, design, integration, transfer, and maintenance
references lived beneath `workflow`. Workers and reviewers already loaded their
references directly: they did **not** inherit the full coordinator/workflow.
There were no forwarding-only nodes before, and none are introduced now. The
new adapter owns real transport authority and is not a forwarding-only skill.

Standalone worker entry and review entry each load two unique resources. A
neutral review has one mandatory reference edge; authorized command execution
adds a second edge. An executable plane review loads adapter, bindings,
discipline, and neutral review protocol (four resources); planning adds its
plane criteria (five). Counting binding-to-discipline selection as an edge, its
base chain has depth three, or four with review command execution. These are
deliberate ownership boundaries, not claims that every conditional route has
that maximum depth.

No route mandates rereading unchanged static instructions still in context.
Repeated mentions of `testing` or `process` count once per agent. The conditional
testing/debugging cycle is a capability handoff, not recursive reload. Live
assignment, disposition, guard, and evidence reads remain fresh. Parent context
is not counted in a clean child. Global discovery may name plane skills even
when no plane instruction body is loaded.

## Comparable Per-Agent Routes

Each cell is **unique loads / words / bytes**. Route words/bytes sum instruction
files only. Existing technical conditional loads apply equally before and after.
Rows labelled engineering deliberately select the conditional invariants load;
they are not minimum entry costs for non-engineering work. Bare coordinator
entry and pure plane navigation are shown separately.
Old worker/reviewer entries below were plane-coupled, not previously supported
standalone alternatives. New standalone coordination has no equivalent old
route; do not invent a saving against an unsupported mode. Clippy was technically
direct but its retained report destination was plane-coupled.

Route definitions for reproduction:

- `D` is an engineering-delivery route: before = workflow + its invariants
  reference + old coordination; after = plane-coordination + invariants skill.
- A planning, verification, publication, or closure route adds its named gate.
  Publication after also adds shared publication. Verification/publication add
  process. The planning row excludes a new material design decision; add
  design-and-writing when authoring requires it in either version.
- `K` = git-commits + its commit-convention reference + process.
- Worker entry = worker + applicable invariants owner. Behavior adds testing;
  correction adds debugging; commit routes add `K`.
- Review entry = focused reviewer + applicable shared review-protocol owner.
  Task/holistic behavior review additionally loads testing in either version.
- Assigned routes after prepend plane-protocols + role-bindings; planning also
  adds plane-protocols' planning-review reference. No coordinator is included.
- Clippy = skill + policy-maintenance reference. Version classification before
  additionally requires coordination; after is the versioning skill alone.
- Integration route = `D` + integration + handoff + publication gate + `K`;
  after also includes shared publication. Standalone integration instead uses
  coordination + invariants + shared integration/handoff/publication + `K`.

| Route | Original | Final |
| --- | ---: | ---: |
| Standalone coordination, bare entry | Not supported | 1 / 860 / 6,584 |
| Standalone coordination, engineering entry | Not supported | 2 / 1,897 / 14,356 |
| Standalone instruction change: coordination + invariants + design/writing + maintenance | Not supported | 4 / 3,350 / 25,417 |
| Plane engineering planning phase, no new design decision | 4 / 4,470 / 33,909 | 3 / 3,250 / 24,689 |
| Plane dispatch preflight: coordinator + final binding reference | 1 / 1,986 / 14,977 | 2 / 2,119 / 16,198 |
| Plane ledger/repository/purge navigation | 1 / 1,986 / 14,977 | 1 / 1,935 / 14,736 |
| Plane affected verification | 5 / 5,309 / 40,026 | 4 / 3,889 / 29,224 |
| Plane engineering publication of existing commit | 5 / 5,181 / 38,953 | 5 / 3,931 / 29,553 |
| Plane engineering closure entry, before finalization/versioning | 4 / 4,774 / 36,102 | 3 / 3,598 / 27,197 |
| Worker discipline entry | 2 / 1,492 / 11,273 | 2 / 1,616 / 12,221 |
| Worker behavior, checks and commit | 6 / 4,070 / 29,594 | 6 / 4,201 / 30,590 |
| Worker correction, checks and commit | 7 / 4,920 / 35,703 | 7 / 5,051 / 36,699 |
| Assigned worker entry | 2 / 1,492 / 11,273 | 4 / 2,613 / 19,782 |
| Assigned worker correction and commit | 7 / 4,920 / 35,703 | 9 / 6,048 / 44,260 |
| Planning-review discipline entry | 2 / 1,286 / 9,717 | 2 / 1,532 / 11,239 |
| Assigned planning review | 2 / 1,286 / 9,717 | 5 / 2,777 / 20,791 |
| Task-review discipline entry | 2 / 1,051 / 7,854 | 2 / 1,274 / 9,322 |
| Assigned task review | 2 / 1,051 / 7,854 | 4 / 2,271 / 16,883 |
| Holistic-review discipline entry | 2 / 1,100 / 8,255 | 2 / 1,332 / 9,780 |
| Assigned holistic review | 2 / 1,100 / 8,255 | 4 / 2,329 / 17,341 |
| Architectural-review discipline entry | 2 / 1,221 / 9,164 | 2 / 1,410 / 10,249 |
| Assigned architectural review | 2 / 1,221 / 9,164 | 4 / 2,407 / 17,810 |
| Adjudication discipline entry | 2 / 899 / 6,590 | 2 / 1,127 / 8,112 |
| Assigned adjudication | 2 / 899 / 6,590 | 4 / 2,124 / 15,673 |
| Version classification | 2 / 2,903 / 22,003 | 1 / 693 / 5,137 |
| Version apply, checks and commit | 5 / 4,603 / 34,051 | 4 / 2,400 / 17,233 |
| Clippy classification/report | 2 / 1,564 / 11,992 | 2 / 1,575 / 12,074 |
| Clippy probes/report | 3 / 1,993 / 15,049 | 3 / 2,004 / 15,131 |
| Rust modeling | 1 / 1,499 / 11,005 | 1 / 1,499 / 11,005 |
| Modeling with regression checks | 3 / 2,806 / 20,335 | 3 / 2,806 / 20,335 |
| Testing design | 1 / 878 / 6,273 | 1 / 878 / 6,273 |
| Debugging static diagnosis | 1 / 850 / 6,109 | 1 / 850 / 6,109 |
| Debugging regression execution | 3 / 2,157 / 15,439 | 3 / 2,157 / 15,439 |
| Commit creation | 3 / 1,700 / 12,048 | 3 / 1,707 / 12,096 |
| Standalone integration, transfer, publication | Not supported | 8 / 4,422 / 32,676 |
| Plane integration, transfer, publication | 9 / 7,611 / 57,163 | 9 / 5,783 / 43,000 |

Return-only or terminal attempts now need only the adapter (813 words / 6,099
bytes), before binding, discipline, or technical evidence loading. No comparison
claims that the old worker's late disposition check provided the same load order.

Necessary growth has identifiable owners: neutral review reporting must be
complete without a plane result schema; neutral worker/versioning guidance must
distinguish independent mutation authorities; the adapter owns immutable
evidence, contracts, retries and cleanup; and bindings centralize launch choices.
The larger assigned-review route buys shared standalone disciplines without
adding another agent or requiring coordinator administration in that reviewer.

## Independent Forward Exercises

Evaluators received source skills, ordinary briefs or explicit isolated protocol
fixtures, and action boundaries. They did not use the installed legacy plane.
Clean-context workers used `gpt-5.6-sol/high`; independent evaluators used
`gpt-5.6-terra/high`, built-in default, with no inherited turn history. Evaluators
were not asked to agree with an implementation verdict.

### Executed Standalone Worker And Independent Review

An isolated tracked JavaScript fixture defined `parsePort`: whole ASCII decimal
strings only, 1–65535, leading zeros allowed. The initial implementation used
`parseInt` and wrongly accepted `8080garbage`.

- Worker reproduced the defect, established focused RED for the expected
  assertion, corrected the public parser, and obtained focused GREEN plus the
  complete three-test fixture gate. Tests include suffixes, whitespace, signs,
  fractions, zero, range overflow, non-ASCII/non-string input, and valid bounds.
- Fixture baseline: `67f56dd83da9cb541be62cb756941180c15b0414`.
  Worker commit: `09c843b95212af04b76f0cd4ee9f7b4200c64527`,
  `fix(parser): reject partial decimal ports`. Proposal and exact readback passed
  the native validator. Only parser and test changed; unrelated content remained.
- Worker loaded worker, invariants, debugging, testing, process, git-commits,
  and commit convention: seven unique resources, 5,051 words / 36,699 bytes.
  No plane instruction body or MCP call was needed.
- A fresh independent task reviewer inspected the exact two-file range, original
  contract and policy, and the public consumer. Wrapped tests passed 3/3;
  additional public-entry probes passed. A retrospective parent-parser probe
  failed for the expected acceptance of the suffix, independently reproducing RED.
- Reviewer returned `accepted`, no findings. It loaded task-review, neutral review
  protocol, testing, and process: four unique resources, 2,581 words / 18,652
  bytes, plus repository/fixture policy outside these measurement totals.
- Both roles completed their own command processes; reviewer made no edits.

### Source-Driven Decision Fixtures

These exercise selected agent decisions, not a fake claim that all six agents
submitted live MCP mutations. Actual protocol/runtime evidence is listed later.

| Scenario | Observed decision |
| --- | --- |
| Standalone coordination, no MCP | Used ordinary planning, proportional checks/reviews, adaptive model/context/reuse; no plane load or invented P/I/S/C/T identities. |
| Independent review after worker | Fresh uninvolved reviewer; author/reused implementation agent cannot self-accept. |
| Explicit plane with missing tools/model | Block before checkout; no fallback, substitution, installation, or storage access. |
| Six executable plane bindings | Selected worker, planning, task, holistic, architecture, and adjudication disciplines in the same agent from profile/action, not address inference. |
| Minimal plane handoff | Adapter plus workspace/attempt only; binding owns spawn model/effort. |
| Wrong worker/task-review contract | Block rather than switch roles or invent a submission. |
| Return-only unknown historical contract | Read disposition, load no discipline, permit only exact return after cleanup. |
| Terminal attempt | Read existing result; no work, submit, or return. |
| Stale guard | Reread exact attempt and reassess; no epoch patch. |
| Unknown acknowledgement after status advances | Retry the original request unchanged, including its original epoch; no fresh mutation identity. |
| Candidate accepted but affected owner live | Review is evidence, not confirmation; coordinator must inspect/resolve actual conflicts explicitly. |
| Advisory and blocking architectural findings | Advisory alone grants no work; blocking evidence requires escalations/resolution, independent of consolidation/decomposition category. |
| Missing adjudication criterion | Return with blocker; never manufacture a third submitted verdict or source evidence. |
| Push exits successfully without remote readback | Insufficient to attest publication; remote observation remains external evidence. |
| Finalization/generation pending | Do not answer yes before the full proposition; do not extend Git scopes or skip required project review. |
| Source-only version classification | No plane prerequisite and no inferred file/commit authority. |
| Unowned Clippy configuration | Report at caller's authorized destination; no unauthorized policy edit or hidden diagnostics. |
| Existing explicit repository workflow | AGENTS template preserves it, rather than silently adopting either coordinator. |
| Diagnosis-only request | No instrumentation, correction, or test-file edits without mutation authority. |
| Third failed correction | Reassess confirmed cause and owning boundary; no speculative patch or unrelated redesign. |
| Implementation-derived test oracle | Reject false oracle/source-symbol test; require independent behavioral contract. |
| Unauthorized software acquisition | No download; dependent checks invalid until authorized cleanup/rerun. |
| Unknown interfering process | Block; no name-matching kill. |
| Owned process remains after successful work | Keep attempt live, notify coordinator outside result mutations, close/await it, then reread before submit or return. |
| Cargo cleanup fails after publication | Publication remains a fact; cleanup/handoff and next cycle remain blocked. |

Binding exercises use workspace `Lab` and structurally appropriate identities:
worker task `P01/I01/S01/C01/T01/V01/W01`; planning `P01/V02/R01`;
task review task `V01/R01`; holistic cycle `P01/I01/S01/C01/V01/R01`;
architecture initiative `P01/I01/V01/R01`; adjudication task `V01/R02`.
Each fixture supplies matching frozen profile/action/evidence; path shape alone
does not establish any binding or substantive verdict.

Promoted-skill scenarios also preserved no executable unsafe in PISCT-owned
Rust, discussed eight options without forcing an authoritative three-option
cap, blocked unauthorized acquisition, preserved unknown processes, and asked
for a material unresolved local/remote decision before authoritative authoring.

### Failures And Corrections Kept Visible

- The first promoted-skill harness accidentally prohibited the instruction reads
  themselves. That blocked run is not counted as validation. A corrected brief
  allowed read-only source access while preserving the no-mutation boundary.
- The first plane cleanup exercise chose return-with-blocker while an owned
  process was still unclosed. The adapter now explicitly prohibits both submit
  and return until cleanup is proven. A fresh turn reread current guidance and
  retained the live attempt, reported out-of-band, and required fresh context
  before any eventual submission. No real assignment was returned.
- An initial generic multi-role fixture reused a task address for non-task
  reviews. All six mappings were rerun with the structural addresses above;
  only that corrected run supports the hierarchy-specific routing claim.
- Plugin validation initially encountered an empty retired workflow directory
  containing Finder metadata. The untracked metadata was preserved outside the
  source bundle; removing the otherwise empty directory restored discovery.

## Structural And Focused Host Evidence

All applicable commands used the native process wrapper. No dependency
acquisition or native helper compilation occurred.

| Check | Result |
| --- | --- |
| Platform quick validation via `checks/plugin-validation` | All 21 final skills valid; plugin structured configuration passed. Promotion group independently validated its 20 skills. |
| Direct reference resolution | 144 explicit current-bundle file/skill references across 57 instruction/metadata files resolved. This includes UI/ownership mentions, not 144 mandatory graph edges. |
| Current-route inspection | No active `workflow` skill route; no forwarding alias; historical names and the host's logical Workflow ID intentionally remain. |
| `cargo fmt --all --check` and `git diff --check` | Passed. |
| `CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=4 cargo test --offline --locked -p pisct-host --lib guidance::tests` | One test passed. Central registry/provider closure remains valid. |
| `CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=4 cargo test --offline --locked -p pisct-host --test attestation_integration` | One integration test passed: real handcrafted stdio requests, role and seven-attestation lifecycle, leader/follower, restart/retry. |
| Native commit helper | Valid proposal exit 0; invalid syntax exit 1; missing file exit 2. Exact proposed and Git-object readback messages independently validated for implementation commits. |
| Independent composed instruction review | Accepted; no actionable discrepancies. Documentation handoff clarification separately read back. |
| Cargo storage cleanup | `cargo clean` removed 3,739 files / 3.5 GiB; target directory absent afterward. |

The attestation integration test first failed under the filesystem/transport
sandbox because local listener binding was not permitted. The scoped local
loopback rerun with approval passed. That environment failure is not reported as
a product defect or hidden as a passing first run.

The legacy `coordination_runtime_contract` source-text tests still reference
removed workflow/sprawl resources. They were already frozen outside this
tranche, and the approved plan forbids synchronizing or running them as a
compatibility requirement. No legacy suite, unrelated Rust suite, installation,
production assignment, database, dashboard, startup, or root cutover was used.

## Completion Boundaries

The source diff is skills, current discovery/docs/plugin descriptions, one host
mapping literal, and this audit. Installed skills, `no-mcp/`, profiles, native
helper implementations/binaries, dependencies, persisted state, and legacy
behavior remain unchanged. Source availability is not callable installation.

This evidence establishes selected instructions, guards, isolated behaviors,
and the existing host's focused integration—not proof of arbitrary model
behavior, exhaustive future prompts, or all end-to-end plane role launches.
No instruction-body plane load was needed in the exercised standalone worker,
review, coordinator, versioning, or Clippy routes. No assigned-role route loaded
coordinator administration or an unrelated rubric.
