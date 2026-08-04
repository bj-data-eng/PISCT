# Planning Status

## 1. Active Packet

The standalone P04 packet is the only active planning authority.

| Artifact | Administrative status | Reviewed revision | Reviewed artifact commit |
| --- | --- | --- | --- |
| `plans/specs/p04-server-owned-hierarchy.md` | reviewed | `0c9fbbd9ec9e5cfe382392f0af6ffb8c6c23bc83fcbc5fdd39dc513727ef8d64` | `a1f7d597d1d4d2f85329f6a6b240ab5768b47758` |
| `plans/sequences/p04-server-owned-hierarchy.md` | reviewed | `fd1ff97297f13865137791c147f10933aee0884d4f26a7dcb537b48b286db504` | `1016919184a5c2693057a801e144393b1e72e76a` |
| `plans/cycles/p04-server-owned-hierarchy-c01-atomic-hierarchy-cutover.md` | complete | `1fc37bce7280e5cc27ba27b4763ddf35a2ad7763e409a5c7cd208ed51a42bf2a` | `624f4a8f8bd89914a84dea5c63b78d411b3ac0e1` |
| `plans/cycles/p04-server-owned-hierarchy-c02-declarative-harness-foundation.md` | complete | `0f00faac02fba94f693edfffbf5388524b0c0ca2caa1289e734e39d6caf99e7e` | `5f70414b33c713830cfa83eb2d2e1152423b6671` |
| `plans/cycles/p04-server-owned-hierarchy-c03-lifecycle-authority-matrix.md` | complete | `9001ee145bc93636c1600470cd02f19bd3c111e77401982823cf544b9f3f1b14` | `8d588fff59d6c72c4adebd821d2c616cc5f92a54` |
| `plans/cycles/p04-server-owned-hierarchy-c04-generated-lifecycle-model-cases.md` | complete | `fe72fddd0cd30279c0d012ec9fd4daaa58192d4c7969d691fb9d1520e86f02a7` | `3368e1fcf6687820f27cb97f46545a9a4c9e8062` |
| `plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md` | complete | `6e47465b194b56d94780457c552adef9283f43d7be4cbbc1a0adaa717be40432` | `d19fe26b9af52c7cf7b88fef3ad37ad0a6d923da` |
| `plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv` | reviewed companion matrix | `d7f75dcebfd97984051006bb40ec86b6a9ec1278eb3480acd6bbc5eb436518fa` | `3b6e348e4f49e14c2b453b11af58e37877e4e657` |
| `plans/cycles/p04-server-owned-hierarchy-c06-case-lifecycle-kernel-foundation.md` | complete | `b835321c3177fe2de132c871642b0d6c71b457495af277e9950ccab12a877765` | `26b737bc27183f672f85388c1643d847d2fdc712` |
| `plans/cycles/p04-server-owned-hierarchy-c07-c05-behavioral-kernel-cutover.md` | in progress | `14f299e93e66e1fa3a2e12616ea22566d7dcc0e05a6384b40ddcfd4ddc274eb9` | `3c684ce5729e822d91878ea3cce8d430a28deab6` |

`C05 Replanning And Dependency Topology` is complete, published, and present on
`origin/main` at `af18e963b2ad7f1773251acc8978f71eb3f25d3e`. Its immutable historical
matrix has 28 product-behavior rows (`TOP-01..10`, `NEG-01..14`, `RPL-01..03`,
and `RES-03`) plus four coordination/audit rows (`COV-01..04`). The historical
matrix and report digests remain unchanged, but the four coordination rows are
not product tests and cannot earn behavioral coverage.

The reviewed specification and sequence insert four kernel cycles before the
structured planning-review work now assigned to C10. C06 establishes the sealed
case lifecycle and external-consumer integration boundary; C07 migrates C05's 28
product cases and retires the four executable audit rows; C08 migrates generated
lifecycle cases; and C09 consolidates remaining scenarios, tiers, receipt audit,
and the complete handoff inventory for a separately planned legacy-test retrofit.
C06 is complete and published at
`c45ad7144de032b874af23427143c4500094631d`. C07 is the current active cycle;
no C08 or later cycle plan exists.

C05's exact historical characterization rerun remains:

```sh
SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
```

Its former 32-row digest is historical characterization, not the successor
kernel report. The C06-C09 migration prepares expectations before transport,
requires explicit public readback before oracle advancement, and awards coverage
only from compared, cleanup-closed authoritative receipts.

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
