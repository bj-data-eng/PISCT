# Integration-Repository Work

Use only when current committed evidence establishes a separate integration
repository and the caller explicitly includes its work. Workspace membership
never transfers write authority.

A source owner supplies its exact immutable reviewed candidate after authorized
publication and remote readback. Prove it remains fetchable at the named identity;
a later descendant does not silently replace it. Re-fetch only with authority.
If durable transfer is needed, read `handoff-contracts.md` directly.

Change only artifacts owned by the integration repository under current policy:
for example dependency pins, adapters, composition tests, or generated outputs.
Keep each source repository's implementation with its owner. Resolve actual
dependency identity, compatibility, generators, commands, and authorized paths
from source; missing ownership or tooling is a blocker.

Verify the promotion/adaptation, candidate provenance, generated-output authority,
and affected composition and failure behavior. Use the ordinary task and holistic
rubrics when those reviews are required by the caller; do not invent another
review role or impose a delivery hierarchy. Pointer-only work still needs its
applicable evidence. Unrelated source edits, pointer churn, missing required
checks/reviews, or hand-edited generated output invalidate the promotion.

For authorized publication, load `publication.md` directly. Report source and
integration identities, exact changed contracts, verification/review outcomes,
publication/readback when performed, and preserved unrelated state. A transfer
does not expand the receiving owner's scope or replace its governing authority.
