# P02 Root-Cause Resolution

## Boundary

This source-only repair tranche uses standalone coordination. It does not alter
the installed plane, live database, frozen P01 planning, plugin installation,
release, remote Git state, or plane lifecycle. The existing P01 commits
`6cbb73d`, `ef08704`, and `883c76d` remain unchanged ancestors.

The following is an implementation record, not a second planning authority or
live ledger update. Pending observations are not claimed as fixes.

## Resolution Map

| Entry | Cause / disposition | Source checkpoint and evidence |
| --- | --- | --- |
| D01 | Corrected unnecessary absolute-invocation guidance. | `769da5a`; source process and commit guidance use PATH after version/shadowing preflight; executable semantics unchanged. |
| D02 | Corrected uppercase canonical workspace example. | `769da5a`; lowercase logical names remain distinct from display titles and directories. |
| D03 | Confirmed external consumer limitation; no host correction claimed. | Matching Codex input-schema compaction erases request definitions before rendering; measurements below. A client/interoperability change requires a separate decision. |
| D04 | Clarified plane gates versus independently authorized standalone work. | `769da5a`; no new plane action or lifecycle rule. |
| D05 | Replaced architectural review's blanket delegation restriction. | `769da5a`; bounded evidence helpers, critical-source verification, complete coverage, and sole assigned reviewer verdict. |
| D06 | Corrected all three admission owners. | Ledger RED `912c09f` / GREEN `9a51775`; core RED `cb6c6a0` / GREEN `9b59755`; Git RED `bac8bf5` / GREEN `88900e0`. Existing MCP correction `ef08704` retained. |
| D07 | No code change justified. | Current Git recognition predicates agree. Traversal skipping and file-reference rejection are intentionally different caller policies. |
| D08 | Established the user-derived delivery-envelope guidance. | `769da5a`; in-envelope refinement/blocker resolution needs no repeated approval; reviews confer no authority. |
| D09 | Corrected the missing-setup/stale-evidence distinction. | RED `ad4e86d` / GREEN `ed0bda0`; three-state core tests and response-driven host establishment pass. |
| D10 | Measured repeated decoding corrected; original release delay remains unresolved. | Characterization `15d28c8` / implementation `ba20631`; exact-stage decoding drops 220 to 80 passes over individual payloads. Comparable debug timing improves; no installed-release fix is claimed. |
| D11 | Corrected routine versus exact evidence reads. | RED `d4e98e9` / GREEN `ce618e4`; typed summaries and complete frozen submitted spans, including after later Git changes/shutdown. |
| D12 | Corrected accepted-review and consumed-candidate navigation. | RED `d4e98e9` / GREEN `ce618e4`; exact retained provenance, fresh-status recovery, and nullable erased legacy anchors. |
| D13 | Source testing policy implemented. | `ca477f2`; test-only RED before code, preserved GREEN descendant, isolated review reproduction; independent fixture below. |
| D14 | Corrected test placement and affected-target guidance. | `804f15e` moves the unchanged row module; five row tests and dashboard all-target Clippy pass. Guidance is in `769da5a`. |
| D15 | Corrected semantic impact and retained execution compatibility. | RED `c489ef9` / GREEN `0f212fd`; unchanged predecessor authority survives cold replay, legacy broad-generation W/R evidence, unrelated partial purge, and newer-attempt ordering. |

## Validation Evidence

### Ledger admission

The RED target executed 11 tests: six passed and five failed behaviorally.
Oversized constructor inputs, deserialization bypasses, and invalid historical
contract classification were exposed. The same target passes after correction.
Default tests: 24 unit, 11 integration, three doctests. Schema-enabled tests:
25 unit, 11 integration, three doctests. Both all-targets Clippy configurations
passed with unsafe forbidden and warnings denied. Maximum Tokio capacity opens
and shuts down; valid v1 JSON and database records remain byte-identical.

### Independent testing-skill forward exercise

A reviewer uninvolved in writing the guidance implemented an isolated Python
positivity fix from a requirement that zero is not positive. Fixture history:
baseline `5bb0642`, test-only RED `f352c57`, production-only GREEN `ec9dde2`.
The same focused unittest failed with the intended assertion at RED and passed
at GREEN; all three boundary cases passed. Proposal and exact-readback validators
passed for all three fixture messages. This is a fixture exercise, not a claim
about arbitrary model behavior.

The evaluator identified ambiguous no-commit wording; the follow-up guidance
unit `769da5a` makes commit-based applicability explicit. Documentation exceptions,
read-only exact-tree extraction, historical combined commits, missing tooling,
and cleanup blockers were also examined. Fixture commands used the existing
wrapper and already-present tools; no plane access was required.

### Core and Git admission

Core's focused RED ran seven unit tests: three passed and four exposed oversized
constructor, deserialization, and intrinsic-decoding bypasses. The separate four
opening tests already passed. GREEN passes all eleven; the schema-enabled
all-targets Clippy check also passes. Valid v3 bytes and historical rejection
behavior remain unchanged; no limits are clamped or rewritten.

Git's focused RED ran five tests: three passed, while `MAX_PERMITS + 1` and
`usize::MAX` were incorrectly accepted. GREEN passes all five. The full Git suite
passes 21 unit and 52 integration tests, plus its empty doctest suite; all-targets
Clippy passes with unsafe forbidden and warnings denied. The maximum valid
capacity opens and drains, while unrelated semantic limits keep their prior range.

### Independent coordination/guidance scenarios

A non-author evaluator used isolated PATH fixtures to exercise healthy discovery,
alias/function shadowing, an earlier incompatible `pisct 0.2.0`, and no CLI.
Instruction-forward cases covered ordinary no-commit work, authorized RED
checkpoints, in-envelope blockers, outside-envelope proposals, incomplete
architectural helper coverage, forbidden helper plane mutations, independent
standalone review, and cleanup blockers. These were instruction/fixture checks,
not simulated proof of arbitrary agents or live-plane transitions.

Structured plugin validation and all bundled platform skill validations pass.
Direct resolution of 66 named skill links and two relative Markdown links in
the 13 changed instruction resources succeeds. A preliminary all-bundle link
scan encountered two literal attribution-template examples; these are not routes
or failures in the changed guidance. No prose-matching behavior checker was added.

### Initial lifecycle preparation and dashboard targets

The core's three focused initial-basis tests distinguish unestablished, unknown,
and current authority. The host journey discovers the required preparation
inputs and current project guard from public responses, then calls the existing
establishment operation; it invents no source, policy, or toolchain values.
The owner-produced preparation information is not a ready action offer.

The dashboard module move is mechanical: all five existing row-validation tests
pass unchanged. Dashboard all-target Clippy passes with unsafe forbidden and
warnings denied; library-only linting is not used as proof for changed tests.
The composed core/host/dashboard all-target Clippy also passes at this checkpoint.

### Retained-authority characterization checkpoint

`15d28c8` records four passing tests before the decoding optimization. They cover
immutable history through archive changes and cold replay, rejection of
noncanonical execution/completion/basis payloads by each authority consumer,
future execution epochs, and malformed tuples. These are characterization
tests, not fabricated RED failures or timing-threshold assertions.

### Routine and exact evidence navigation

The host evidence-navigation, inspection-client, inspection-contract, and wire
fixture suites pass eleven tests; served/received schema parity passes separately.
Routine implementation submissions retain status, verification, attempt, and
span count. The explicit workspace-qualified evidence selector returns the
originating complete submission, not today's repository observation. A focused
core test compares its full JSON with independently constructed submitted
evidence, then adds a second Git commit and shuts down Git observation: both
later reads still return the original one-commit evidence exactly.

Historical review packages preserve their frozen documents across later draft
changes and restart. A legacy purge projection whose accepted cursor has no
remaining review anchor first demonstrated an erroneous `CorruptState`; the
corrected status returns a null link without fabricating provenance. Invalid
retained confirmed history still fails. Public inspection views intentionally
change; authoritative submissions and storage encodings do not. The dashboard
uses its already-locked `serde_json` dependency in production for explicit
evidence presentation; no new package or downloaded dependency was introduced.

### Replanning impact and historical execution

`0f212fd` derives semantic changes from immutable confirmed selections rather
than their historical review-presentation deltas. Logical dependency endpoints
prevent incidental version bumps from invalidating unchanged predecessors;
genuine changes still propagate downstream and through the established hierarchy
rules. Current preview, confirmation blocking, and rule inputs use this same
calculation. No historical candidate, assignment, outcome, epoch, or codec is
rewritten.

Private, derived compatibility accepts a retained execution's broader historical
generation only for its exact current selected revision, with surviving confirmed
review provenance, and without weakening source, contract, or prerequisites.
New assignments use the current semantic generation. Partial purge gathers
surviving execution demands before pruning their review anchors; erased legacy
authority is not reconstructed.

The actor regression first persists real Git-backed T02 W01 and accepted R01 at
legacy broad generation G2. After a T03-only G3 revision, cold reopen, unrelated
T03 purge, and another reopen, both T02 actions remain `AcceptedTerminal` without
fabricated W02/R02 or any immutable-history edit. Record existence alone is not
the assertion. A separate admitted-generation test proves newer live, blocked,
and returned W02 cannot be concealed by older accepted W01. The unsuccessful
submission uses the typed `ImplementationStatus::Blocked` outcome. These expanded
fixtures were added during the GREEN unit; only `c489ef9` is claimed as its prior
test-only RED checkpoint.

The complete final core suite passes in both configurations: default has 289
unit, four capacity integration, and three doctests; `json-schema` has 299 unit,
four capacity integration, and three doctests. It includes directional impact,
live-owner, stale-guard, purge, restart, and incremental/rebuild checks.

## Completion Gates

The independent composed review accepted
`883c76d3795949f5a8a34a50ec1fec0f7602f0d4..0f212fd62b5954a54cbc28f1dce3fe8f031c4932`
with no remaining blocking or advisory findings. It also inspected this report
and the final plane-protocol clarification: read-only helpers do not take
coordinator authority. The review accepts the evidenced corrections and honest
dispositions; it does not declare D03 or the original D10 delay fixed.
Ledger synchronization remains a separate supported-interface operation; this
report does not mutate the ledger.

Formatting and the combined core/ledger/Git/host/dashboard all-target Clippy pass
with unsafe forbidden and warnings denied. The locked/offline workspace
all-target compatibility check also passes. Separate ledger default/schema and
Git suites above remain applicable: their production code has not changed since
those recorded checks. No unrelated legacy suite is used.

Dependency inspection confirms optional schema support remains absent from
standalone default core/ledger normal trees and enabled by host composition;
the existing client feature remains exercised by host/dashboard tests. The only
manifest adjustment moves dashboard's already-locked `serde_json` from dev-only
to production use. Root manifests and `Cargo.lock` are unchanged.

All root-owned command wrappers have completed. Final `cargo clean` removed
32,200 build files, reporting 30.1 GiB of logical bytes; APFS cloning means logical
byte counts are not a claim of equivalent physical disk recovery. Temporary
diagnostic fixtures and independent-review storage are removed after recording
their results. Installed tools, release archives, live databases, and the
user-open dashboard are not cleanup targets.

The combined host/dashboard suite passes against the assembled production
changes: host has 88 unit/integration tests plus one doctest; dashboard has 65
unit/integration tests. Its one explicitly ignored Metal visual-baseline test
was not executed, and no new manual native-usability claim is made. The debug
dashboard test link emits the existing large `__eh_frame` warning; it does not
represent a test failure or substitute for affected-target Clippy.

An independent reviewer extracted exact Git checkpoints into owned temporary
trees and reproduced ledger's five expected RED failures followed by eleven
GREEN tests, core admission's four RED failures followed by seven GREEN tests,
Git's two RED failures followed by five GREEN tests, and initial setup's two RED
failures followed by three GREEN tests. It also reproduced the pure D15
predecessor-generation RED and D11's five host failures plus missing core span
count, then D11's six corresponding GREEN tests. D10's four characterization
tests pass at both exact pre- and post-optimization commits; they are not RED.
Package artifacts were recompiled per checkpoint so archived source mtimes
could not cause a prior-state binary to be mistaken for current evidence.

At exact final `0f212fd`, the reviewer independently ran the predecessor-impact
GREEN, both legacy-generation regressions, and two repeated-lineage tests.
All passed. This includes the actual accepted-action state through unrelated
purge and cold replay, plus live/blocked/returned later-attempt ordering. The
reviewer reused the matching feature/target gates above rather than claiming
to rerun the entire matrix independently. All review-owned processes exited;
its temporary exact-checkpoint trees and cloned Cargo storage were removed.

## D10: Retained-History Timing

All measurements use isolated synthetic databases and owned local host sessions,
not the installed plane or live planning. Instrumentation exists only in a
temporary source copy. The small seven-document fixture reproduces its prior
fast debug baseline: about 212 ms to confirm and 46 ms for status.

Increasing history and document size isolates reconstruction cost. With seven
32 KiB documents, confirmations at accepted revisions 1–4 take approximately
0.678, 1.688, 3.240, and 5.256 seconds in debug; status stays 46–49 ms.
Revision-five publication reaches the existing review-package byte limit; this
is a separate resource-policy result, not a latency failure.

Ten accepted revisions of seven 8 KiB documents remain within that limit. A
413-byte archive/unarchive request takes 7.373–7.444 seconds in instrumented
debug. Eleven complete decoder passes process 220 canonical execution/completion
payloads (134,818,057 bytes), consuming 6.569–6.627 seconds, about 89% of the
transition. Mutation queue wait is about 0.009 ms, database apply 2.9–3.7 ms,
and encoding at most 0.721 ms for eight status results plus the acknowledgement.
Eight queued status reads add about 393–403 ms of queue delay rather than
explaining the reconstruction cost.

The locally available optimized `0.10.0` release is an important control. Its
package metadata identifies source `db1265d155a3ea3b3f7ffbed135589b3aabd8cd0` and
Apple Silicon macOS; the extracted host matches its declared checksum and
contains the same repeated-decoder paths. On a copy of the closed synthetic
database, no-queue unarchive takes 524.9/526.9 ms, eight status reads plus archive
611.6/595.3 ms, and cold restart plus status 766.5 ms. Debug times are therefore
not claims about installed-release performance. The original 17.8-second
confirmation/status observation remains unattributed.

The identified repetition occurs in planning/lifecycle reconstruction,
normalization, and machine input validation. Some consumers decode complete
frozen assignments merely to inspect lifecycle-basis history or completion
identities. `ba20631` borrows one fully validated typed decode within each exact
immutable authority stage. Current, proposed, and committed states remain
separate; canonical/corruption checks, epoch policy, and full rebuild comparisons
remain. No cache or concurrent authority architecture was introduced.

The original temporary instrumented source received only the six-file decoding
change for a comparable measurement, excluding the concurrent replanning repair.
The same ten-revision fixture produces:

| Measurement | Before | After |
| --- | ---: | ---: |
| Canonical payload decodes per mutation | 220 | 80 |
| Canonical payload bytes per mutation | 134,818,057 | 49,024,748 |
| Unqueued mutation, debug | 7.443–7.444 s | 3.133–3.159 s |
| Eight queued reads plus mutation, debug | 7.767–7.847 s | 3.507–3.554 s |

The deterministic work reduction is 63.6%; elapsed times are observations, not
test thresholds or release performance promises. The four retained-authority
characterization tests pass after the change. No new release build was needed
for this comparison; the original optimized control remains 0.525–0.527 s and
does not explain the reported 17.8-second delay.

## D03: Consumer-Boundary Loss

The matching desktop executable reports Codex `0.153.4`; the source basis is
`3d2ee51ca2d5db578f328aa75e20aa22c0197c9a`. The baseline raw six-tool catalog is 331,797 bytes
and its local schema references resolve. The observed model declarations instead
expose `request: unknown` for all action, inspect, and plan operations.

The first whole-request loss occurs in Codex's input conversion, not PISCT's
typed deserializer: [MCP conversion](https://github.com/openai/codex/blob/3d2ee51ca2d5db578f328aa75e20aa22c0197c9a/codex-rs/tools/src/mcp_tool.rs#L37)
calls [schema sanitization and compaction](https://github.com/openai/codex/blob/3d2ee51ca2d5db578f328aa75e20aa22c0197c9a/codex-rs/tools/src/json_schema.rs#L25).
At [5,000 normalized schema bytes](https://github.com/openai/codex/blob/3d2ee51ca2d5db578f328aa75e20aa22c0197c9a/codex-rs/tools/src/json_schema/compaction.rs#L16),
it first removes descriptions; if still oversized, it
[replaces local definition-reference schemas with empty objects](https://github.com/openai/codex/blob/3d2ee51ca2d5db578f328aa75e20aa22c0197c9a/codex-rs/tools/src/json_schema/compaction.rs#L95)
and removes the definitions. The
[Responses adapter](https://github.com/openai/codex/blob/3d2ee51ca2d5db578f328aa75e20aa22c0197c9a/codex-rs/tools/src/responses_api.rs#L163)
then passes that converted schema to the
[code-mode declaration collector](https://github.com/openai/codex/blob/3d2ee51ca2d5db578f328aa75e20aa22c0197c9a/codex-rs/tools/src/code_mode.rs#L133).

A faithful diagnostic Python port used the captured catalog and matching source:

| Tool | Normalized bytes | After description removal | Predicted renderer input | Observed top-level request |
| --- | ---: | ---: | ---: | --- |
| action | 11,471 | 8,862 | 648 | All four unknown |
| inspect | 24,811 | 21,056 | 474 | All three unknown |
| plan | 18,456 | 15,256 | 1,881 | All twelve unknown |
| ledger | 5,905 | 4,979 | 4,979 | Concrete; later nested renderer loss |
| purge | 3,294 | 2,635 (hypothetical) | 3,294 | Concrete |
| repository | 4,486 | 3,160 (hypothetical) | 4,486 | Concrete |

All 23 operation names remain. The 20 nested inspect selectors (four status,
twelve read, four preview) exist in raw schemas but their enclosing request is
erased. This is schema-path coverage, not execution of all those operations.
Codex's selected-field schema model also drops unsupported annotations/constraints
earlier; the measured whole-request erasure is the definition-removal pass.

Description removal plus consistently shortened local definition names still
requires 7,604 action, 18,059 inspect, and 13,315 plan bytes. Those specific
lossless candidates do not meet the consumer threshold. Earlier acyclic inlining
also exceeded renderer work budgets. This does not disprove every conceivable
encoding, but no semantics-preserving correction has passed all operations and
nested selectors through an original isolated consumer.

After the D11/D12 inspection additions, a second source-host capture contains
336,337 JSON bytes, the same six tools and 23 operations, and 21 inspect selectors
(four status, thirteen read, four preview). Every local input reference resolves.
The same diagnostic port measures inspect at 24,997 normalized bytes, 21,242
after description removal, and 474 at predicted renderer input; the other five
tools' sizes are unchanged. The loss therefore remains after the repairs. Both
captures used isolated host sessions; the owned host exited cleanly and its
temporary database was removed. These measurements remain distinct from a
native Codex converter execution.

The original Rust converter was not built or executed: supported native help
exposes no raw-schema conversion command. The port reproduces the observed
three-tool split, while end-to-end native normalization remains unproven. No
Codex configuration, registration, binary, installed plane, or host schema was
modified. Blind inlining, removing constraints, or splitting tools is not treated
as a fix. The next decision belongs to a separately authorized client or public
interface change.
