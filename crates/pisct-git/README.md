# pisct-git

`pisct-git` is PISCT's passive Git observation and evidence kernel. It exposes
validated, serializable repository facts through an asynchronous, bounded
runtime while keeping Gitoxide and blocking filesystem work private.

`GitRuntime` is the sole async boundary. It observes worktrees, verifies commit
membership, reads bounded committed blobs, resolves explicitly authorized live
file references, and derives or verifies deterministic commit-DAG spans. Its
cloneable handle limits admitted blocking work; shutdown closes admission,
drains accepted work, and retains owned task failures.

The crate reads trusted local worktrees. It never commits, updates references,
writes an index, invokes Git, runs repository-configured programs, contacts a
remote, or recursively inspects submodule worktrees. Submodules are represented
as gitlinks; callers may inspect a submodule by opening its own worktree root.

Repository opening is isolated from user, system, and environment configuration.
Gitoxide 0.87.1's isolated options disable `include` and `includeIf` following;
the crate additionally rejects those directives, executable configuration,
alternates, replacement objects, incomplete history, noncanonical administration
layouts, and symbolic-link or reparse-point object-store entries before reading
evidence.

Status evidence has crate-owned stable classifications and versioned digests.
Index fingerprints cover staged modes, object IDs, conflict stages, and semantic
flags; worktree fingerprints stream regular-file bytes, executable state, or
the exact UTF-8 symlink target. Gitlinks record committed pointers only, with
nested worktree state explicitly uninspected.

Repository observations are optimistic stability evidence rather than atomic
filesystem snapshots: a concurrent filesystem mutation can race any passive
reader and is detected only by the operation's stability checks. Operations
reject unsupported repositories, unsafe configuration, non-UTF-8 evidence, and
configured resource-limit violations without returning partial evidence.
