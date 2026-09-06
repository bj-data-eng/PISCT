---
name: attribution
description: Create, normalize, or check NOTICE.md and accompanying licenses/ material for source-backed third-party attribution. Use for a repository or release, with local license links and upstream homepages; supports license compliance without changing project licensing.
---

# Attribution

Maintain a readable notice and the license material it links to as one artifact
set. The caller owns the repository, inventory scope, acquisition permissions,
and release decision. No plane or other skill is a prerequisite.

## Scope And Sources

- `create` creates the notice and its accompanying license files. `normalize`
  preserves valuable attribution and established paths while correcting the set.
  `check` reports findings without modifying files.
- Establish the covered source distribution or release, target, and features.
  Respect an explicitly limited inventory and label its coverage; do not silently
  expand a direct-dependency request into a transitive audit or claim completeness
  outside the selected scope.
- Use manifests, resolved dependency metadata, existing legal files, vendored
  notices, and bundled-asset sources as applicable. Distinguish shipped material
  from unused, test-only, build-only, and other-target packages; a dependency
  listing alone does not establish redistribution.
- Resolve component names, authorship, license alternatives, and homepages from
  the selected upstream version. Read applicable redistribution conditions and
  retain required copyright and notice material. Never invent authors, years,
  license choices, or missing text; omit unsupported optional author/homepage
  clauses and report the gap.

## Files And Layout

Keep the project's own `LICENSE` separate. Prefer established compatible paths;
otherwise use this layout:

```text
NOTICE.md
licenses/
  upstream-project/
    LICENSE-MIT
    LICENSE-APACHE
    NOTICE.md
```

Group by upstream project, not automatically by crate. Share a file only when
the applicable license and attribution text is identical. Preserve upstream
filenames and legal text verbatim. Add version subdirectories only when selected
versions require different material. Include an upstream NOTICE when applicable;
preserve its required text and a working layout for any included relative links.
Do not copy unrelated upstream examples or bindings merely because they share a
repository, or drop required notices to reduce size.

Use already-present exact source files first. Download missing license/notice
text from the selected upstream version without separate approval unless the
caller restricts downloads. This is reference retrieval, not software acquisition;
it does not authorize downloading code/dependencies or installing tooling.
Conflicting or unavailable material remains an explicit gap, never a fabricated
license or permission to overwrite unrelated files. Check mode leaves repository
files unchanged.

## Notice Style

Use an unnumbered project title and optional verified project link, followed by
`Dependencies`. Order entries by component name; group shared upstream material
when each covered component and attribution remains clear. Add versions where
needed to identify coverage. For each entry, use this shape with actual values:

```text
This product depends on COMPONENT, distributed by UPSTREAM_AUTHOR:

* License: [LICENSE_NAME](licenses/upstream-project/LICENSE)
* Homepage: [PROJECT_NAME](VERIFIED_UPSTREAM_URL)
```

The license link is local and relative to the notice; the homepage is external.
Preserve dual-license alternatives unless an authoritative selection exists.
Identify adapted/vendored code accurately and retain existing modification
notices. Upstream source links may supplement, not replace, the included material.

## Validate And Deliver

Compare copied text with its source. Resolve all local links in both repository
and delivered-package layouts; check homepages without claiming reachability when
access is blocked. Remove template labels from output. On dependency changes,
compare the relevant license/attribution material before reusing or replacing it.

Package the notice and licenses together unchanged; builds should not acquire
licenses. Do not introduce a dependency crawler, provenance registry, or generator
for ordinary attribution work. Report coverage, paths, source/link checks, and
unresolved conditions. Support compliance without presenting an incomplete
inventory or a generated notice as proof of every legal obligation being met.
