# CLI-first cutover acceptance

This records the source-only 0.11.0 cutover on Apple Silicon macOS. It does not
claim installation, publication, migration, or advancement of the installed
0.10.0 plane. The previous P01/P02 history and real databases were preserved.

## Reviewed source and checkpoints

The implementation begins after `1e53ab91a1633191dad69ea310ff7d5f5b02d5f9`.
The native artifact's source basis is
`969d363e191f923c176efb05d39ca12b45b1754b`. Subsequent acceptance-report
changes do not change those packaged executable bytes.

| Boundary | Representative commits |
| --- | --- |
| Coherent snapshots, preparation binding, short guarded writes | `26a4712` RED, `3cc3b8c` implementation |
| Incomplete draft editing and publication validation | `606b235` RED, `187d07a` implementation |
| Owner reconstruction and direct application | `7f22add`, `3f41d64`, `ee0d406`, `28384fc` |
| Stateless repository confirmation | `3e8af22` RED, `ee0d406` implementation |
| Paired native installation | `ca30cb8` RED, `ffe50b2` implementation |
| Turso pre.8 and narrowly scoped startup admission | `8033abe`, `2988bb0` RED, `f797b73` correction |
| Direct dashboard and transport retirement | `bc694f0` |
| Response-driven commands, registry retention, lifecycle/finding offers | `f2c82e6`, `08e5b5a`, `4caafdf` RED checkpoints; `3a1f04f` implementation |
| CLI-only package and source skills | `da59d7f` RED, `ab108d1`, `bcebd07` |
| Mechanical generation fixture and manual timing observation | `6062aab`, `cd7a737` |
| Actual-package returned-command fixture | `8c5c877` |
| Native refresh scroll regression | `8cf8015` RED, `969d363` correction |

Proposed messages and exact committed readbacks were checked with the existing
commit helper. Mechanical version assertions and the generation constructor
fixture were corrected as mechanical changes, not claimed as behavioral RED.
The Apache license's upstream final blank line is an inspected imported-text
`git diff --check` exception; its bytes were preserved from locked Clap 4.6.6.

## Storage admission amendment

The authorized Turso 0.8.0-pre.8 upgrade did not resolve simultaneous shared-WAL
startup. The approved correction is an empty persistent `<database>.open.lock`
file with nonblocking OS locking around backend/connection/schema startup only.
It is not a writer-session lock, PID ownership record, election mechanism, or
whole-command lock. Already-open readers/writers and different databases remain
independent. Kernel descriptor closure releases the lock on exit. A busy opener
returns typed contention and requires an unchanged fresh invocation.

The independent opening review accepted the narrowed lifetime. Focused tests
covered simultaneous registry bootstrap, held admission, process exit, symlink
and hard-link attacks, bounded retry, read-only opening, and unchanged-data
recovery; the concurrent registry case also passed 20 repeated executions.

## Executed validation

Commands used already-acquired locked dependencies and the process wrapper.
The installed 0.1.0 wrapper/validator was used only under the explicit bootstrap
exception; source 0.2.0 was not installed into the real PATH.

- Formatting and all-target workspace Clippy passed with unsafe code forbidden
  and warnings denied. The owned Rust scan found no executable unsafe forms.
- All surviving crate suites passed: core, database, host, generation, ledger,
  dashboard, CLI, commit, process, Git, state machine, and its macros. Retired
  transport suites and schema-feature variants were not retained or rerun.
- Core included 302 unit tests, capacity boundaries, restart/rebuild, stale
  preparation, replanning, role/effect exclusion, and lifecycle evidence.
- CLI passed 32 unit, 15 commit, 18 coordination, 3 discovery, 16 installation,
  5 packaging, and 13 process behavior tests. Its ignored process helper is
  invoked by the behavior tests. Six process cases initially hit sandbox denial
  at their loopback control listener; the unchanged suite passed outside that
  sandbox, including signal, parent-loss, and descendant cleanup.
- The 18 independent raw-CLI journeys covered incomplete drafts; review versus
  explicit confirmation; W02/R02 rework; adjudication; all seven attestations;
  two workspaces with identical role addresses; returned-role rejection;
  repository previews across processes; affected-owner purge, restart and code
  reuse; generation and unsafe destinations; and 388 rows with every cell type,
  exact revisions and guarded pagination.
- Database and host multiprocess tests exercised coherent readers, short writes,
  allocation conflicts, stale preparation, cross-domain purge/checkout, and
  unchanged retries. An absent registry remained absent after listing. Missing
  registered storage was not silently initialized.
- Dashboard passed 59 ordinary library tests, startup, and populated native
  fixture tests. Six light/dark document, ledger, and graph raster fixtures
  passed on the real Apple M3 Metal adapter. Sandbox denial of a Metal adapter
  was kept separate from that successful native execution.
- Python packaging/installation/plugin tests passed 51 cases with two
  package-dependent cases deferred until an actual extracted artifact existed.
  Both actual-package journeys subsequently passed against the extracted native
  artifact without Cargo, source-tree DTOs, or a resident host.
  Structured plugin checks and all 22 platform skill validations passed.
- Offline normal-dependency inspection showed 12 workspace packages and no
  `pisct-mcp`, `pisct-runtime`, RMCP, or Schemars edge. The host is library-only;
  the distribution has no MCP registration or resident host executable.

### Independent cold-context source-skill exercise

A fresh agent used progressive public help and returned information, not Rust
source or DTO constructors. Its 59 calls stayed in one explicitly named
temporary registry/workspace. It created five planning documents, published a
thin candidate, submitted a justified changes-requested finding, abandoned that
candidate, revised and republished, accepted the replacement, and explicitly
confirmed it. Final state was accepted revision 2 at epoch 18. The terminal role
retained its frozen evidence and exposed no replay command.

The fixture's role simulation is not proof of independent reviewer behavior or
arbitrary model performance. Other role bindings, missing capabilities,
return-only disposition, cleanup failure, and retry handling were analytically
traced; mismatch, terminal state, existing-draft recovery, and both planning
verdicts were executed. Every owned process and temporary fixture was closed.

One minor help friction remains: abandoning a candidate leaves its mutable draft,
which a fresh caller may discover through a rejected start-draft call followed
by draft status. This was recoverable through public information.

## Measurements

The manual database observation is reproducible with:

```sh
cargo test --offline --locked -p pisct-db --test write_latency \
  prepared_file_backed_writes_report_apply_upper_bounds -- --exact --ignored --nocapture
```

Eight samples per fresh file-backed case, macOS/aarch64, unoptimized test build,
no competing writer. Snapshot preparation and batch construction are excluded
from the whole-apply interval. The latter includes binding validation, local
mutex admission, query-only switching, BEGIN IMMEDIATE, CAS, DML, COMMIT and
return: it bounds the transaction interval but is not an exact lock timer.

| Work per sample | Whole-apply min / upper median / max (ms) | Snapshot upper median (ms) |
| --- | --- | --- |
| 1 fact | 0.602 / 0.680 / 1.373 | 0.610 |
| 128 facts | 24.702 / 31.174 / 40.141 | 4.286 |
| 64 facts + 64 one-KiB documents | 50.541 / 60.751 / 72.627 | 4.495 |

These are observations, not timing gates or claims about other machines or
optimized builds. Preparation grows with retained history and is deliberately
outside the write transaction.

## Follow-up bookkeeping inventory

The cutover preserves these mechanisms for the separately authorized
simplification review; their presence here is not a compatibility promise:

| Retained mechanism | Current purpose / friction to examine |
| --- | --- |
| Project epoch plus draft revision | Stale domain edits; callers still supply both |
| Candidate publication, reviewer acceptance, coordinator confirmation | Frozen independent evidence and separate adoption |
| Path versions and exact W/R identities | Immutable history, issued identities, late-agent rejection |
| Lifecycle basis file | Policy/toolchain/configuration and scoped source inputs remain explicit |
| Frozen worker verification basis | Submission repeats evidence selected by its return contract |
| Finding resolution and adjudication records | Explicit retry/replacement/remediation authority and disputes |
| Seven Boolean attestations | Skill-owned external work, not server execution or verification |
| Repository preview files | Stateless exact intent/evidence with reobservation on confirmation |
| Navigation continuation files | Guarded bounded reads across invocations |
| Private database revision and shared allocation preparation | Cross-process atomicity; never another agent-supplied guard |
| Startup OS lock | Turso shared-WAL initialization workaround only |
| Full retained-document snapshot and owner rebuild | Correctness-first reconstruction; measure before caching or deletion |
| Project-wide scope partition | Avoid duplicate ownership; ancestors derive descendant scopes |

The next review should ask which concrete failure each prevents, what is already
covered elsewhere, what can be derived instead of supplied, and which underlying
rules/records can be removed together. This tranche adds no retry daemon,
reservation service, command-receipt subsystem, or parallel coordination model.

### Native defect found during acceptance

The first optimized archive at `cd7a737` exposed an actual scrolling regression.
After scrolling inside a long clause to observations 27–40, an unchanged refresh
returned the viewport to the clause header and observations 01–08. The user
confirmed no intervening input. A fresh snapshot allocated a new `Arc<Document>`;
the application mistook pointer inequality for content change and requested
top-alignment of the visible clause.

Two test-only RED cases at `8cf8015` reproduced the lost visible paragraph with
actual clipped egui paint output, for both accepted and unchanged draft content.
The correction compares displayed document content rather than allocation
identity solely for the scroll decision. Every new snapshot and its guarded
links still replace the old view. The same RED cases passed at `969d363`, alongside
changed-draft clause-context and selection-deferral coverage; the complete affected
dashboard suite and all-target Clippy passed. An independent reviewer found no
blocking source defect in the correction. The pre-fix archive is not the final
deliverable.

### Optimized CLI and isolated installation observations

The pre-scroll-fix artifact had the same CLI/domain implementation as the final
source; these observations are not claims about all workloads. Ten fresh-process
samples read a populated fixture with 388 ledger rows and planning history:

| Command | Median (ms) | Range (ms) | JSON bytes |
| --- | --- | --- | --- |
| Registry list | 5.53 | 4.91–6.19 | 278 |
| Workspace status | 114.62 | 112.81–116.00 | 404 |
| Project status | 160.61 | 160.08–161.64 | 5,880 |
| Ledger status | 115.10 | 113.93–116.11 | 562 |
| Exact ledger row | 121.09 | 119.22–132.14 | 588 |

The query-only dashboard example in the unoptimized build observed ten complete
snapshot/reconstruction-plus-table reads at 475.87–503.27 ms, returning 19,417
encoded bytes. This intentionally includes reconstruction rather than claiming
database-open speed alone.

The real trusted-hook command was exercised only in an isolated home: paired
installation took 202.62 ms, healthy unchanged invocation 85.03 ms, uninstall
99.55 ms, and repeated uninstall 6.12 ms. Both installed commands reported 0.2.0.
The unchanged hook was quiet; all calls completed within its ten-second deadline.
The temporary installation was removed, not copied to the real PATH.

## Package, native window, and final review

The optimized, stripped Apple Silicon package was built from `969d363` using
the locked native-release profile. The builder's packaged-binary smoke checks
and structured plugin validation passed. Its invocation-owned build storage
was reclaimed; the two actual-package journeys passed again in 2.097 seconds.

| Artifact | Bytes |
| --- | ---: |
| `pisct` | 24,090,064 |
| `pisct-dashboard` | 31,403,440 |
| `pisct-0.11.0-aarch64-apple-darwin.tar.gz` | 24,809,948 |

The verified archive SHA-256 is
`07176c2149cb8a979e09720f2113b2f9f1e56f93e5415407625a0a1adcb0090e`.
The package contains no Cargo build tree or host service. It was not installed
or published. A temporary `.app` supplied macOS accessibility metadata for UI
automation; its executable was compared byte-for-byte with the packaged binary.

The user confirmed that unchanged periodic refresh preserved scrolling in the
corrected debug build. That manual session reached its configured ten-minute
wrapper deadline and exited with timeout 124 and proven process-group cleanup,
not an application crash. The optimized packaged dashboard was then reopened
with a one-hour test limit and reported `Metal · Apple M3`.

For a true accepted-content update, the user scrolled within
`dashboard-other/P01/I03`. The CLI added a fourth `Live refresh check` section
without changing its prior long clause. A separate agent reviewed the exact
frozen fixture package and submitted an accepted result at epoch 10. The
coordinator preview reported only I03 affected, no blockers, and confirmation
advanced to epoch 11 / accepted revision 2. This was isolated UI test data,
not production planning or a claim about fresh plane-launch policy.

The user observed the epoch change to 11 with no scroll-position change, then
found the added section using document search and explicitly accepted the check
as successful. A read-only native screenshot independently showed the new epoch
while the viewport remained within observations 79–92 of the long third clause.
This proves the tested append-after-visible-content update, not arbitrary
preservation after rewriting the visible text or changing preceding geometry.
Changed same-address draft content retains the existing clause-header fallback.

The user's difficulty locating the new section remains a separate presentation
and navigation concern; the user previously made visual polish non-priority.
The native update check does not establish polished information design.

Earlier real-window checks on the same cutover exercised a single-click ledger
detail transition, copying an exact address through the system clipboard,
reaching the bottom table controls, native window resizing, focus-paused polling,
and standard window closure. Those observations supplement the deterministic
fixtures; they are not a general native-UI conformance claim.

The final optimized window used 156,320 KiB resident memory at one populated,
scrolled view. This is one process observation, not a peak or total-memory
guarantee. Closing its standard window returned exit 0 through the wrapper;
an exact process audit found neither its dashboard nor release-build processes.
`cargo clean` reclaimed 23,541 files / 19.1 GiB. The final archive/checksum and
pre-existing release artifacts were retained; isolated test data are disposable.

The independent composed review accepted
`1e53ab91a1633191dad69ea310ff7d5f5b02d5f9..969d363e191f923c176efb05d39ca12b45b1754b`
and this validation record with no remaining blocking findings. It inspected
the source boundaries, validation summaries, actual package, native refresh
correction and update evidence, and cleanup. Its residual limitations are the
scroll scope stated above, the deliberately unchanged real installation/data,
and the byte-exact imported-license whitespace exception.

The two invocation-owned temporary roots were removed after their processes
closed, including disposable test databases, extracted binaries, the pre-fix
archive, and temporary input files. No real workspace database or installed
binary was removed. The final source change is this documentation-only record;
it does not require another executable build.
