PISCT
=====

Project information:

* [PISCT repository](https://github.com/bj-data-eng/PISCT)
* [PISCT license](LICENSE)

Dependencies
============

This inventory covers the immediate production dependencies of the PISCT CLI,
host, dashboard, and their PISCT-owned library crates for the Apple Silicon macOS
distribution and Windows platform adapters, plus the adapted/vendored material
identified below. It is not a
complete inventory of transitive dependencies. Versions identify the selected
packages; license links resolve to accompanying files and homepages lead upstream.

This product depends on cargo_metadata 0.18.1 by Oliver Schneider:

* License: [MIT](licenses/cargo-metadata/LICENSE-MIT)
* Homepage: [cargo_metadata](https://github.com/oli-obk/cargo_metadata)

This product depends on clap 4.6.6, copyright its individual contributors:

* License: [MIT](licenses/clap/LICENSE-MIT) OR [Apache-2.0](licenses/clap/LICENSE-APACHE)
* Homepage: [Clap](https://github.com/clap-rs/clap)

This product depends on eframe 0.36.1 and egui 0.36.1 by Emil Ernerfeldt, and egui_extras 0.36.1 by Dominik Rössler, Emil Ernerfeldt, and René Rössler:

* License: [MIT](licenses/egui/LICENSE-MIT) OR [Apache-2.0](licenses/egui/LICENSE-APACHE)
* Homepage: [egui](https://github.com/emilk/egui)

This product depends on egui_commonmark 0.25.0 by Erlend Walstad:

* License: [MIT](licenses/egui-commonmark/LICENSE-MIT) OR [Apache-2.0](licenses/egui-commonmark/LICENSE-APACHE)
* Homepage: [egui_commonmark](https://github.com/lampsitter/egui_commonmark)

This product depends on egui_ltreeview 0.9.0 by Leonard Schüngel:

* License: [MIT](licenses/egui_ltreeview/LICENSE)
* Homepage: [egui_ltreeview](https://github.com/LennysLounge/egui_ltreeview)

This product depends on flate2 1.1.10 by Alex Crichton and Josh Triplett:

* License: [MIT](licenses/flate2/LICENSE-MIT) OR [Apache-2.0](licenses/flate2/LICENSE-APACHE)
* Homepage: [flate2](https://github.com/rust-lang/flate2-rs)

This product depends on get-size2 0.10.1 by Denis Kerp and Nicolas:

* License: [MIT](licenses/get-size2/LICENSE)
* Homepage: [get-size2](https://github.com/bircni/get-size2)

The selected package supplies MIT license text; its manifest also declares
Apache-2.0 as an alternative, without accompanying Apache license material.

This product depends on gix 0.83.0 by Sebastian Thiel:

* License: [MIT](licenses/gitoxide/LICENSE-MIT) OR [Apache-2.0](licenses/gitoxide/LICENSE-APACHE)
* Homepage: [gitoxide](https://github.com/GitoxideLabs/gitoxide)

This product depends on glob 0.3.3 by The Rust Project Developers:

* License: [MIT](licenses/glob/LICENSE-MIT) OR [Apache-2.0](licenses/glob/LICENSE-APACHE)
* Homepage: [glob](https://github.com/rust-lang/glob)

This product depends on imara-diff 0.1.8 by pascalkuthe:

* License: [Apache-2.0](licenses/imara-diff/LICENSE)
* Homepage: [imara-diff](https://github.com/pascalkuthe/imara-diff)

This product depends on objc2-foundation 0.3.2, distributed by the objc2 project:

* License: [Upstream licensing notice (MIT)](licenses/objc2/LICENSE.md)
* Homepage: [objc2](https://github.com/madsmtm/objc2)

This product depends on oxc_allocator, oxc_parser, and oxc_span 0.138.0 by Boshen and Oxc contributors:

* License: [MIT](licenses/oxc/LICENSE)
* Homepage: [Oxc](https://github.com/oxc-project/oxc)

This product depends on pulldown-cmark 0.13.4 by Raph Levien and Marcus Klaas de Vries:

* License: [MIT](licenses/pulldown-cmark/LICENSE)
* Homepage: [pulldown-cmark](https://github.com/raphlinus/pulldown-cmark)

This product depends on ra_ap_hir, ra_ap_ide_db, ra_ap_load-cargo,
ra_ap_paths, ra_ap_project_model, ra_ap_syntax, and ra_ap_vfs 0.0.349,
distributed by the rust-analyzer team:

* License: [MIT](licenses/rust-analyzer/LICENSE-MIT) OR [Apache-2.0](licenses/rust-analyzer/LICENSE-APACHE)
* Homepage: [rust-analyzer](https://github.com/rust-lang/rust-analyzer)

This product depends on ruff_python_ast and ruff_text_size 0.0.3 by Charlie Marsh,
and ruff_python_parser 0.0.3 by Charlie Marsh and the RustPython Team:

* License: [MIT and upstream third-party notices](licenses/ruff/LICENSE)
* Homepage: [Ruff](https://github.com/astral-sh/ruff)

This product depends on rustix 1.1.4 by Dan Gohman and Jakub Konka:

* License: [Apache-2.0 WITH LLVM-exception](licenses/rustix/LICENSE-Apache-2.0_WITH_LLVM-exception) OR [Apache-2.0](licenses/rustix/LICENSE-APACHE) OR [MIT](licenses/rustix/LICENSE-MIT)
* Attribution: [COPYRIGHT](licenses/rustix/COPYRIGHT)
* Homepage: [rustix](https://github.com/bytecodealliance/rustix)

This product depends on salsa and salsa-macro-rules 0.28.2, distributed by Salsa developers:

* License: [MIT](licenses/salsa/LICENSE-MIT) OR [Apache-2.0](licenses/salsa/LICENSE-APACHE)
* Homepage: [Salsa](https://github.com/salsa-rs/salsa)

This product depends on serde 1.0.229 by Erick Tryzelaar and David Tolnay:

* License: [MIT](licenses/serde/LICENSE-MIT) OR [Apache-2.0](licenses/serde/LICENSE-APACHE)
* Homepage: [Serde](https://serde.rs)

This product depends on serde_json 1.0.151 by Erick Tryzelaar and David Tolnay:

* License: [MIT](licenses/serde-json/LICENSE-MIT) OR [Apache-2.0](licenses/serde-json/LICENSE-APACHE)
* Homepage: [serde_json](https://github.com/serde-rs/json)

This product depends on sha2 0.11.0 by RustCrypto Developers:

* License: [MIT](licenses/rustcrypto-hashes/LICENSE-MIT) OR [Apache-2.0](licenses/rustcrypto-hashes/LICENSE-APACHE)
* Homepage: [RustCrypto hashes](https://github.com/RustCrypto/hashes)

This product depends on sysctl 0.7.1 by Johannes Lundberg, Ivan Temchenko, and Fabian Freyer:

* License: [MIT](licenses/sysctl/LICENSE-MIT)
* Homepage: [sysctl-rs](https://github.com/johalun/sysctl-rs)

This product depends on tar 0.4.46 by Alex Crichton:

* License: [MIT](licenses/tar/LICENSE-MIT) OR [Apache-2.0](licenses/tar/LICENSE-APACHE)
* Homepage: [tar](https://github.com/composefs/tar-rs)

This product depends on tempfile 3.27.0 by Steven Allen, The Rust Project Developers, Ashley Mannix, and Jason White:

* License: [MIT](licenses/tempfile/LICENSE-MIT) OR [Apache-2.0](licenses/tempfile/LICENSE-APACHE)
* Homepage: [tempfile](https://github.com/Stebalien/tempfile)

This product depends on thiserror 1.0.69 by David Tolnay:

* License: [MIT](licenses/thiserror/LICENSE-MIT) OR [Apache-2.0](licenses/thiserror/LICENSE-APACHE)
* Homepage: [thiserror](https://github.com/dtolnay/thiserror)

This product depends on tokio 1.53.1 and tokio-util 0.7.18 by Tokio Contributors:

* License: [MIT](licenses/tokio/LICENSE)
* Homepage: [Tokio](https://tokio.rs)

This product depends on turso 0.8.3 by the Turso authors:

* License: [MIT](licenses/turso/LICENSE.md)
* Homepage: [Turso](https://github.com/tursodatabase/turso)

This product depends on unicode-ident 1.0.24 by David Tolnay:

* License: ([MIT](licenses/unicode-ident/LICENSE-MIT) OR [Apache-2.0](licenses/unicode-ident/LICENSE-APACHE)) AND [Unicode-3.0](licenses/unicode-ident/LICENSE-UNICODE)
* Homepage: [unicode-ident](https://github.com/dtolnay/unicode-ident)

This product depends on unicode-properties 0.1.4 by Charles Lew and Manish Goregaokar:

* License: [MIT](licenses/unicode-properties/LICENSE-MIT) OR [Apache-2.0](licenses/unicode-properties/LICENSE-APACHE)
* Attribution: [COPYRIGHT](licenses/unicode-properties/COPYRIGHT)
* Homepage: [unicode-properties](https://github.com/unicode-rs/unicode-properties)

This product depends on walkdir 2.5.0 by Andrew Gallant:

* License: [Unlicense](licenses/walkdir/UNLICENSE) OR [MIT](licenses/walkdir/LICENSE-MIT)
* Attribution: [COPYING](licenses/walkdir/COPYING)
* Homepage: [walkdir](https://github.com/BurntSushi/walkdir)

Windows Platform Adapters
=========================

These production dependencies are selected only on Windows. Test-only helpers
are outside this production inventory.

This product depends on fs4 1.1.0, distributed by its contributors:

* License: [MIT](licenses/fs4/LICENSE-MIT) OR [Apache-2.0](licenses/fs4/LICENSE-APACHE)
* Homepage: [fs4](https://github.com/al8n/fs4)

This product depends on sysinfo 0.37.2 by Guillaume Gomez:

* License: [MIT](licenses/sysinfo/LICENSE)
* Homepage: [sysinfo](https://github.com/GuillaumeGomez/sysinfo)

This product depends on winapi-util 0.1.11 by Andrew Gallant:

* License: [Unlicense](licenses/winapi-util/UNLICENSE) OR [MIT](licenses/winapi-util/LICENSE-MIT)
* Homepage: [winapi-util](https://github.com/BurntSushi/winapi-util)

This product depends on win-custody 0.1.1, distributed by its contributors:

* License: [MIT](licenses/win-custody/LICENSE-MIT) OR [Apache-2.0](licenses/win-custody/LICENSE-APACHE)
* Homepage: [Win-Custody.rs](https://github.com/115dkk/Win-Custody.rs)

This product depends on win32job 2.0.3 by Ohad Ravid:

* License: [MIT](licenses/win32job/LICENSE-MIT) OR [Apache-2.0](licenses/win32job/LICENSE-APACHE)
* Homepage: [win32job-rs](https://github.com/ohadravid/win32job-rs)

This product depends on windows-permissions 0.2.4 by Daniel Dulaney:

* License: [Upstream MIT declaration](licenses/windows-permissions/Cargo.toml)
* Homepage: [windows-permissions-rs](https://github.com/danieldulaney/windows-permissions-rs)

The selected package and its source commit declare MIT licensing but supply no
separate license text. The accompanying manifest preserves that declaration;
this inventory does not claim the missing text has been supplied.

Adapted And Vendored Material
============================

The pisct-loc counting library adapts rustloclib from rustloc 0.29.0,
commit `f3e87fe8ffd1a24882d6d9d6817f60b7b91b554c`, copyright (c) 2025 Arthur Debert.
PISCT adapts discovery, Git reads, reporting, and Cargo-probe behavior while
preserving the language counting and classification pipeline and library tests:

* License: [MIT](licenses/rustloc/LICENSE)
* Homepage: [rustloc](https://github.com/arthur-debert/rustloc)
* Source: [selected commit](https://github.com/arthur-debert/rustloc/tree/f3e87fe8ffd1a24882d6d9d6817f60b7b91b554c)

The pisct:pragmatic-rust skill adapts the Pragmatic Rust Guidelines,
copyright (c) Microsoft Corporation. PISCT splits the guidelines into section
files, adds a rule index and usage notes, and states the content of the upstream
pictures in text; the upstream revision the text was taken from is not recorded:

* License: [MIT](licenses/rust-guidelines/LICENSE.md)
* Homepage: [Pragmatic Rust Guidelines](https://github.com/microsoft/rust-guidelines)

The pisct:pragmatic-typescript skill adapts Google's TypeScript Style Guide from
`google/styleguide` commit `d5c987a7133aab84efc0f374de9015a2b48bf9fd`. PISCT
rewrites and reorganizes the rules under its own rule IDs, removes
Google-internal rules, and marks its adapted rules and local additions where
they appear:

* License: [Creative Commons Attribution 3.0 Unported](licenses/google-styleguide/LICENSE)
* Homepage: [TypeScript Style Guide](https://google.github.io/styleguide/tsguide.html)
* Source: [selected commit](https://github.com/google/styleguide/tree/d5c987a7133aab84efc0f374de9015a2b48bf9fd)

The pisct:asd-ste100, pisct:plain-language and pisct:de-ai skills copy the
skills of the same names from writing-skills 0.7.0, commit
`03bd5bb33e0760cf44c32822d2d79d7e2c42c6a6`, copyright (c) 2026 Surendran B.
PISCT adds an `agents/openai.yaml` file to each skill. The asd-ste100 and
plain-language skills name de-ai as `pisct:de-ai`. The description of
de-ai limits its final pass to text from another writing-style skill. The
`compatibility` key of the asd-ste100 frontmatter is under `metadata`, and the
plain-language skill ends with a newline:

* License: [MIT](licenses/writing-skills/LICENSE)
* Homepage: [writing-skills](https://github.com/surendranb/writing-skills)
* Source: [selected commit](https://github.com/surendranb/writing-skills/tree/03bd5bb33e0760cf44c32822d2d79d7e2c42c6a6)


The dashboard embeds the unmodified InterVariable font from Inter 4.1,
copyright (c) 2016 The Inter Project Authors:

* License: [SIL Open Font License 1.1](licenses/inter/LICENSE.txt)
* Homepage: [Inter](https://github.com/rsms/inter)

The linked epaint_default_fonts 0.36.1 package includes these font assets.
Inter replaces Ubuntu Light in the dashboard's active font families; Hack and
the emoji fonts remain available:

* Hack, copyright 2018 Source Foundry Authors, with Bitstream Vera material
  copyright 2003 Bitstream Inc. and public-domain DejaVu contributions:
  [MIT and Bitstream Vera licenses and notices](licenses/egui-fonts/Hack-Regular.txt).
  Homepage: [Hack](https://github.com/source-foundry/Hack).
* Noto Emoji, copyright 2013 Google Inc.:
  [SIL Open Font License 1.1](licenses/egui-fonts/OFL.txt).
  Homepage: [Noto Emoji](https://fonts.google.com/noto/specimen/Noto+Emoji).
* Ubuntu Light, copyright 2011 Canonical Ltd.:
  [Ubuntu Font Licence 1.0](licenses/egui-fonts/UFL.txt).
  Homepage: [Ubuntu font](https://design.ubuntu.com/font).
* emoji-icon-font, copyright (c) 2014 John Slegers:
  [MIT](licenses/egui-fonts/emoji-icon-font-mit-license.txt).
  Homepage: [emoji-icon-font](https://github.com/jslegers/emoji-icon-font).

Turso includes a vendored copy of crossbeam-skiplist, distributed by the Crossbeam
project developers:

* License: [MIT](licenses/turso/licenses/core/crossbeam-skiplist-mit-license.md) OR [Apache-2.0](licenses/turso/licenses/core/crossbeam-skiplist-apache-license.md)
* Homepage: [crossbeam-skiplist](https://github.com/crossbeam-rs/crossbeam)
