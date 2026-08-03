# Planning Status

## 1. Active Packet

The standalone P04 packet is the only active planning authority.

| Artifact | Administrative status | Reviewed revision | Reviewed artifact commit |
| --- | --- | --- | --- |
| `plans/specs/p04-server-owned-hierarchy.md` | reviewed | `32fc3f86bc647bcbc97e4ab4c4680b1e39d806cd524738769ff91898a2903f9b` | `5d8fdeb415e9b5645309cab5d53f7478e38ac4f7` |
| `plans/sequences/p04-server-owned-hierarchy.md` | reviewed | `2dc3ac8c7b51365f87cd5f9eab518fd9954e1b22b4a78f18dbfd1ea6ab7e80d5` | `cbfe3c1a9e67a62a89303f4eea18e9644ab717d7` |
| `plans/cycles/p04-server-owned-hierarchy-c01-atomic-hierarchy-cutover.md` | complete | `1fc37bce7280e5cc27ba27b4763ddf35a2ad7763e409a5c7cd208ed51a42bf2a` | `624f4a8f8bd89914a84dea5c63b78d411b3ac0e1` |
| `plans/cycles/p04-server-owned-hierarchy-c02-declarative-harness-foundation.md` | complete | `0f00faac02fba94f693edfffbf5388524b0c0ca2caa1289e734e39d6caf99e7e` | `5f70414b33c713830cfa83eb2d2e1152423b6671` |
| `plans/cycles/p04-server-owned-hierarchy-c03-lifecycle-authority-matrix.md` | complete | `9001ee145bc93636c1600470cd02f19bd3c111e77401982823cf544b9f3f1b14` | `8d588fff59d6c72c4adebd821d2c616cc5f92a54` |
| `plans/cycles/p04-server-owned-hierarchy-c04-generated-lifecycle-model-cases.md` | complete | `fe72fddd0cd30279c0d012ec9fd4daaa58192d4c7969d691fb9d1520e86f02a7` | `3368e1fcf6687820f27cb97f46545a9a4c9e8062` |
| `plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md` | in progress | `6e47465b194b56d94780457c552adef9283f43d7be4cbbc1a0adaa717be40432` | `d19fe26b9af52c7cf7b88fef3ad37ad0a6d923da` |
| `plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv` | reviewed companion matrix | `d7f75dcebfd97984051006bb40ec86b6a9ec1278eb3480acd6bbc5eb436518fa` | `3b6e348e4f49e14c2b453b11af58e37877e4e657` |

`C04 Generated Lifecycle Model Cases` received a clean holistic verdict, was
published, and was remotely read back at
`e6f8f4851717615f40efd8254289a152df97f078`. Its handoff freezes the generated
types, pair report, template capabilities, receipt schema, and filters while
leaving dependency topology and active replanning to C05. The current cycle is
`C05 Replanning And Dependency Topology` at that exact base. Its revised 32-row
matrix and 386-line cycle plan received a clean planning review. T03 remains
task-clean at `86bba2290f8b898fd37ce67f7fad82f895d1a76d`; T04 remains task-clean at
`0a60c7029ddd97b604c12d79ddc5701e952a4bbd`. The prior T01, T02, and T05 ranges
at `492e519b5f92e4632f62513691d6d173c8ba888d`,
`8a23219da6f2eba9372a4f9ae03b767ad6a656f0`, and
`c9c80f23bf822d8886c9dda2d1b41bcace159675` are reopened for append-only
correction and fresh complete-range review. T01 is task-clean through its
correction head `e9ca804ac2ac7e9c9788ccfc456c179ac6f9f1e2`; T02 is task-clean through
its correction head `35a479cb67da95c38a8e5e9ef076c0841c487006`; T05 is task-clean through its
correction head `52a83fff3af3b4abf1d41730fdc40423cfd908d3`; T06 is task-clean through
`70bdc52c7eee605a2642c5838f85445e28caae0c`; T07 is task-clean through
`595513f94d5e44edf52438e57496019fa3374620`. Final verification returned C05
to `in_progress` for a closeout-cursor compatibility correction.
The C06 handoff vocabulary is frozen at `RPL-04..07`, `REC-01..09`,
`RES-01/02/04/05`, and the C06 structured review-report writer.
No detailed C06 plan exists before C05 publication. No later detailed cycle
plan exists.

The current T07 authority reruns `replanning-dependency-topology` for exact rows
`TOP-01..10`, `NEG-01..14`, `RPL-01..03`, `RES-03`, and `COV-01..04`, requires
zero residue, and freezes report digest
`sha256:ded8a7e98216edb7941de6bf2000e628ad1340ea7b6b44008a83f0ff73018ba9`.
Its exact overlay rerun is:

```sh
SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
```

Receipt stability uses a sealed runtime provenance record whose typed
`FixtureIdentity` binds the program fixture definition to independently prepared
workspace and Git anchors. Its exact per-phase, per-slot facts are captured
before candidate observation normalization and received by the receipt rather
than copied from it; unmarked Git and digest evidence remains verbatim in the
evidence link, and missing, stale, or tampered provenance fails closed.

The documented fast, comprehensive, and stress tier reruns remain mandatory.

## 2. Historical Evidence

The legacy trees are immutable evidence at
`8e1851aa8c888ab4fcf08cdf250401f70bc3dcef`, not active instructions.

| Legacy tree | Baseline and current tree object | Classification |
| --- | --- | --- |
| `plans/P03-coordination-core-correction/` | `07337501ee6d98fad4692253c34746c332773709` | completed immutable P03 baseline |
| `plans/P04-server-owned-hierarchy/` | `93a66315b6cabf6a2c2c8eff95b2e6424a639e25` | immutable superseded P04 export snapshot |

Former plugin-installation, installed-runtime, and Codex-restart language inside
those trees is historical only. It is not a current gate, generator input, or
downstream planning reference.

## 3. Execution Boundary

Development uses the installed standalone `surgeist-agent` skill and the active
packet above. It does not install, start, or query the product plugin or a
coordination database to reconstruct planning. Each later cycle plan is written
only after its predecessor is reviewed, published, remotely verified, and
handed off.
