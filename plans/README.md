# Planning Status

## 1. Active Packet

The standalone P04 packet is the only active planning authority.

| Artifact | Administrative status | Reviewed revision | Reviewed artifact commit |
| --- | --- | --- | --- |
| `plans/specs/p04-server-owned-hierarchy.md` | reviewed | `8f8a328650435298ee41d0e3c3a327e5cac918e30dd849696b171465e2febd74` | `fe035b8af5ec9db0a41e85bbf4c69771c1b114ca` |
| `plans/sequences/p04-server-owned-hierarchy.md` | reviewed | `7b5318f4a14d010d6b8a693d2cbaa9bd6066e18a4dfd58788d9fca04520bd0e5` | `f0c7c3c8d6de74e7f3fe420dbd215c78828beb90` |
| `plans/cycles/p04-server-owned-hierarchy-c01-atomic-hierarchy-cutover.md` | complete | `1fc37bce7280e5cc27ba27b4763ddf35a2ad7763e409a5c7cd208ed51a42bf2a` | `624f4a8f8bd89914a84dea5c63b78d411b3ac0e1` |
| `plans/cycles/p04-server-owned-hierarchy-c02-declarative-harness-foundation.md` | complete | `0f00faac02fba94f693edfffbf5388524b0c0ca2caa1289e734e39d6caf99e7e` | `5f70414b33c713830cfa83eb2d2e1152423b6671` |
| `plans/cycles/p04-server-owned-hierarchy-c03-lifecycle-authority-matrix.md` | in progress | `1de24b4c8d7de089c38c1207f5e4b1482495666553f68c2dd3172368a7c1bb33` | `6f51fda6e890d159508dc514c90d6db5184860fb` |

The current cycle is `C03 Lifecycle And Authority Matrix`, its recorded cycle
base is `5f70414b33c713830cfa83eb2d2e1152423b6671`, and its next action is cycle-plan
review.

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
