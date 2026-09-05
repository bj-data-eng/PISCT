# PISCT Generation

`pisct-generation` renders one deterministic Markdown document from an immutable,
accepted planning snapshot produced by `pisct-core`. It is a synchronous library:
it does not access the filesystem, database, Git, network, processes, or lifecycle.

Core owns selection, validation, relationships, exact historical references, and
snapshot consistency. This crate owns presentation only. The standalone host
owns guarded writing to an explicitly attached repository; generation does not
commit, publish, answer an attestation, or advance planning.

The output contains a generated-file warning followed by selected P/I/S/C/T
documents in canonical hierarchical order. Each block has an H1 title, its exact
path/version subtitle, and original local clause numbers. Headings deeper than
Markdown's six levels retain their full clause number at H6. Authored Markdown
bodies are preserved, not repaired, parsed, or reinterpreted.

Generated relationship blocks are unnumbered. Dependencies are explicit directed
edges; scopes name logical repositories, not filesystem roots. Named references
link to exact document/clause anchors. Historical referenced clauses appear once
in an appendix; lineage does not cause whole historical plans to be copied.

The output includes no generated timestamps, filesystem roots, operational
epochs, private IDs, or digests. Authored Markdown may of course contain such
text; the renderer preserves it.

`GenerationLimits` defaults to 64 MiB of complete UTF-8 output. This operational
bound is not persisted and is independent of core's snapshot-content bound and
semantic document limits. Oversized output fails with a typed error and no
partial document. `GeneratedMarkdown::document_count()` counts selected source
documents only, not historical clause excerpts.

Only `pisct-core` is a production dependency. Its authoritative model is reused
without introducing a second input schema or weakening constructors. Tests use
independent expected Markdown fixtures and exercise core through public APIs.

```rust
use pisct_core::GenerationPlanning;
use pisct_generation::{GeneratedMarkdown, GenerationError, GenerationLimits, render};

fn format_accepted(planning: &GenerationPlanning) -> Result<GeneratedMarkdown, GenerationError> {
    render(planning, &GenerationLimits::default())
}
```
