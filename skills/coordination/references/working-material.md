# Working Material And Caches

Use for scratch files, captured output, build caches, and cleanup during
authorized work, at verification completion, after landing, and at pause points.

Keep owned drafts, captured output, and tracker inputs in the repository's
ignored scratch location, grouped by topic or issue. Separate current authoring
inputs from historical review evidence, reference captures, and build output.
Honor a tool's required temporary location without making a second copy. Stream
routine successful output. Retain logs, reports, and exact inputs only while a
concrete consumer needs them.

Build output is reconstructible cache, not review evidence. Prefer the existing
reusable build cache when the verification context permits; use a separate one
for a concrete isolation or tool requirement and name it in the current handoff.
A cache outside a worktree survives removing that worktree, so account for it
explicitly. At verification completion and at pause points, review which owned
caches still have a concrete upcoming consumer. Within cleanup authority, remove
the unused ones promptly and keep the useful ones regardless of size. Never
delete an active cache or one another owner holds.

Retain reusable Cargo build artifacts across completed tasks. Run `cargo clean`
when explicitly requested, when disk-pressure advice calls for cleanup, or when
needed to resolve an evidenced artifact problem. Coordinate cleanup with active
workers and preserve artifacts needed by outstanding verification or packaging.

After publication or a settled operation, retire consumed owned scratch inputs,
duplicate source copies, and intermediate captures within cleanup authority.
Before relying on Git recovery, establish the source commit or blob and account
for local differences. A historical preservation hash records a checkpoint; it
does not make every guarded file a permanent retention requirement. Keep final scoped review evidence needed for later
composition, unresolved findings, and unfinished drafts.

When reorganizing retained evidence, preserve immutable bytes and verify moved or
losslessly compressed content. Update active links and consumers, and record a
small old-to-new path mapping when historical records must keep their original
paths. Do not introduce a second progress registry or routine per-file manifests
to organize storage. Remove only owned consumed files: shared monitoring,
reporting, configuration, and reference material may have other consumers. Never
sweep shared files by age, prefix, or extension, or purge history as incidental
cleanup.
