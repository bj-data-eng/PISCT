# Planning Status

## 1. Active Packet

P07 Structured Planning-Review Evidence is the only active planning authority.

| Artifact | Administrative status | Reviewed revision | Reviewed artifact commit |
| --- | --- | --- | --- |
| `plans/specs/p07-structured-planning-review-evidence.md` | reviewed | `3ea522041632a43b49719f6cf491536fcf68d9937bca85fe36161d7f39188096` | `44c5d40bb97cc345278951c29dee67a1b5932fc1` |
| `plans/sequences/p07-structured-planning-review-evidence.md` | reviewed | `5734060e8379ec9b8dce1e6964bffbe488089ec12d2d401ba214b106ce45da56` | `1fb074dbd09c0ac28d6f67120294029eeb7d4b6d` |
| `plans/cycles/p07-structured-planning-review-evidence-c01-versioned-report-association-storage.md` | complete | `c79aedc40881af02a24f1ff11a12bf64a6e18f0f585454617ae8f696482c4511` | `ee7468fc59339fa0ea9b6d851d2a8ca82e96c24a` |
| `plans/cycles/p07-structured-planning-review-evidence-c02-attributable-bounded-review-readback.md` | complete | `b667aa7371b52d1efb310e129eac67954f28d7ebe66ec8be77b26639e52cc344` | `a89baa52e218e45d6c920352fc4e0dd91f52cab3` |
| `plans/cycles/p07-structured-planning-review-evidence-c03-atomic-structured-review-decisions.md` | complete | `1d6c11f7fe457e1c5474232d1f0c9f8ae68af17f8331f8817349b88383026a0b` | `c2ddb7b3534e41b9c64d26004cf16bd15a7ebe9c` |
| `plans/cycles/p07-structured-planning-review-evidence-c04-production-contract-closure.md` | complete | `084249965fd4e8ca290c23f2f1afc1bfbdbae84b7ba32c92e0eb4d1c6848480d` | `6d7c07280446e1f3e27d8dd2fba6c470f3587c88` |

P07 carries forward the still-required product outcome as one structured,
durable planning-review report contract. It does not revive a planning kernel,
coverage inventory, plan parser, test-completion oracle, or import/export system.

The reviewed sequence has four ordered leaf cycles: versioned report-association
storage, attributable bounded readback, atomic structured review decisions with
administrative-recovery separation, and production contract closure. C01 is
published and remotely verified at
`28279fe7870aa1155c6fe7c49d81a5ae20a3b563`; C02 is published and remotely
verified at `acc99d9b20a73de2911a186c431780d219713a1e`; C03 is published and
remotely verified at `fce332910342396ad705934a968d0330117a236c`. C04 is the only
current detailed cycle plan and uses that published C03 candidate as its cycle
base. Its reviewed boundary closes real stdio evidence and source-accurate
agent-facing guidance without changing C01-C03 production behavior or mutating
the root repository. Both implementation tasks and the validator-lifecycle fix
are clean; final cycle verification and holistic review remain before
publication and leaf handoff.

The former standalone P04 packet and its C07 `in_progress` marker are superseded
planning evidence, not active instructions. Its completed behavior remains
source/test history and receives no plan-identifier, matrix, digest, or inventory
authority in P07.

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
