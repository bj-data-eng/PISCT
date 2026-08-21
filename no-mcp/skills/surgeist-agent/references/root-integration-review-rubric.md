# Root Integration Review Rubric

Inputs: root current cycle plan plus exact reviewed specification/sequence sources, crate candidate report, old/new pointer SHAs, root exact range, submodule log, generated API delta, facade changes, and root command evidence.

Return `CLEAN` only when all items pass:

1. **Candidate provenance:** the exact leaf SHA is committed, freshly fetched from root's authoritative `.gitmodules` remote, reachable from leaf remote `main`, and backed by clean task/holistic reviews and focused checks. Local object presence is not proof.
2. **Intentional pin:** the pointer selects the reported immutable candidate—not merely the newest leaf-main commit—and `git diff --submodule=log` matches the handoff. Any rewind or sidegrade is explicitly authorized.
3. **Compatibility:** the candidate composes with all currently pinned crates and root behavior; dependency and feature constraints remain valid.
4. **Adapter ownership:** Surgeist-to-Surgeist conversion remains in root; leaf front doors are used without private-path reach-through or duplicated interpretation.
5. **Root surface:** facade reexports, adapters, errors, docs, examples, defaults, features, and public API classification are complete.
6. **API artifacts:** source remains authoritative; root's generator produced the delta after the leaf commit was visible; no artifact was hand-edited.
7. **Root evidence:** required workspace check, test, Clippy, format, API check, and configured integration commands passed. For an explicitly requested red pin, only the named failing root evidence may remain; unsafe, provenance, ownership, review, and publication gates cannot be waived.
8. **Safety and dependency policy:** no unsafe, forbidden dependency direction, unreviewed feature expansion, or policy bypass is introduced.
9. **Range hygiene:** root changes contain only the intended pointer, artifacts, planning/docs, and reviewed integration implementation.
10. **Publication readiness:** the root range is committed and eligible for automated landing, push, readback, and candidate cleanup.

This rubric reviews root integration correctness. A different new clean-context holistic reviewer then reviews the full root cycle range before publication.
