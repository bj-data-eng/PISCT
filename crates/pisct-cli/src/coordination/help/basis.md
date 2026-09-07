Example: pisct --workspace demo plan establish-lifecycle-basis P01 --epoch 8 --basis basis.json

Read status P01 first. Establish only when its preparation says unestablished, never unknown/stale. The focused file has this shape:
{"check_policy":"checks-v1","toolchain":"rust-1.97","configuration":"default-v1","implementation_source":{"revisions":[]},"finalization_source":null}

Policy/toolchain/configuration strings identify actual inspected evidence; the example does not authorize invented values. Empty source revisions are valid only when no Git scopes are required. For each declared scope use the exact observed attachment revision, for example:
{"scope":{"repository":"source","selector":{"subtree":"src"}},"repository_revision":1}

Populate the revisions array canonically from actual status scopes and read repository NAME. An optional finalization_source has the same {"revisions":[...]} shape. '-' reads stdin once. This file is neither a command envelope nor authorization to run checks.
