# Planning Status

## 1. Active Packet

The standalone P04 packet is the only active planning authority.

| Artifact | Administrative status | Reviewed revision | Reviewed artifact commit |
| --- | --- | --- | --- |
| `plans/specs/p04-server-owned-hierarchy.md` | reviewed | `07134f8ff0018957d63bfb96f7cfa9356b274f536f267faf58300d93b205e31e` | `c9a08d872e66841a2fba602e5a4266f86f2ad3df` |
| `plans/sequences/p04-server-owned-hierarchy.md` | reviewed | `20f1edff1d1f5c3ec7436da002d3fe708dd0014d77bf2850aa28e5416f527fcc` | `ea74069588d5913d5abaff7018255d90e3b4ce7a` |
| `plans/cycles/p04-server-owned-hierarchy-c01-atomic-hierarchy-cutover.md` | complete | `ba339b8b54f79cadb864e10b7016c075f7b26b23f8b2ac7961680312200457e0` | `53035dc69145142d7c7a059352754bd9e8ae1fe8` |

The current cycle is `C01 Atomic Hierarchy Cutover`, its recorded cycle base is
`f63c8810082f34f41566e780d6f7c89bbb2cfcd1`, and its next action is
the C01 final command gate and holistic review. T02 is task-clean at
`c1ff078b544718384085f9301ff68d62cafc3c5b`; failed leader initialization now
releases its generation-owned record and lease deterministically, while the
earlier shared-runtime initialization-race fix remains at
`226ae75a3372dce727465bac865b86b5bc79bf58`. T05 is task-clean at
`727ed2c3de1a3a707026e9ac416d0442825ac944`; its overlapping-suite review
observation was adjudicated non-actionable after the exact serial gate passed.
T06 is task-clean at `716a8725120d573098c27a7979de3cebc9dc7099`. T07 is
task-clean at `4fb9d9b7c164f0e07223d9304c55fa5496900bb7`. T08 is
task-clean at `14b629a4bec44ac2c8308d5ba1ff1c25662a6fcd`; its complete
ordered range and independent coordinator acceptance commands are clean. No
later cycle plan exists.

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
