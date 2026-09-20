PISCT
=====

Project information:

* [PISCT repository](https://github.com/bj-data-eng/PISCT)
* [PISCT license](LICENSE)

Dependencies
============

This inventory covers the immediate production dependencies of the PISCT CLI,
host, dashboard, and their PISCT-owned library crates for the Apple Silicon macOS
distribution, plus the adapted/vendored material identified below. It is not a
complete inventory of transitive dependencies. Versions identify the selected
packages; license links resolve to accompanying files and homepages lead upstream.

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

This product depends on objc2-foundation 0.3.2, distributed by the objc2 project:

* License: [Upstream licensing notice (MIT)](licenses/objc2/LICENSE.md)
* Homepage: [objc2](https://github.com/madsmtm/objc2)

This product depends on pulldown-cmark 0.13.4 by Raph Levien and Marcus Klaas de Vries:

* License: [MIT](licenses/pulldown-cmark/LICENSE)
* Homepage: [pulldown-cmark](https://github.com/raphlinus/pulldown-cmark)

This product depends on rustix 1.1.4 by Dan Gohman and Jakub Konka:

* License: [Apache-2.0 WITH LLVM-exception](licenses/rustix/LICENSE-Apache-2.0_WITH_LLVM-exception) OR [Apache-2.0](licenses/rustix/LICENSE-APACHE) OR [MIT](licenses/rustix/LICENSE-MIT)
* Attribution: [COPYRIGHT](licenses/rustix/COPYRIGHT)
* Homepage: [rustix](https://github.com/bytecodealliance/rustix)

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

This product depends on tokio 1.53.1 and tokio-util 0.7.18 by Tokio Contributors:

* License: [MIT](licenses/tokio/LICENSE)
* Homepage: [Tokio](https://tokio.rs)

This product depends on turso 0.8.0-pre.8 by the Turso authors:

* License: [MIT](licenses/turso/LICENSE.md)
* Homepage: [Turso](https://github.com/tursodatabase/turso)

Adapted And Vendored Material
============================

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
