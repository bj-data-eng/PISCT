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

This product depends on eframe 0.36.1 and egui 0.36.1 by Emil Ernerfeldt, and egui_extras 0.36.1 by Dominik Rössler, Emil Ernerfeldt, and René Rössler:

* License: [MIT](licenses/egui/LICENSE-MIT) OR [Apache-2.0](licenses/egui/LICENSE-APACHE)
* Homepage: [egui](https://github.com/emilk/egui)

This product depends on egui_commonmark 0.25.0 by Erlend Walstad:

* License: [MIT](licenses/egui_commonmark/LICENSE-MIT) OR [Apache-2.0](licenses/egui_commonmark/LICENSE-APACHE)
* Homepage: [egui_commonmark](https://github.com/lampsitter/egui_commonmark)

This product depends on egui_graphs 0.32.0 by Dmitrii Samsonov:

* License: [MIT](licenses/egui_graphs/LICENSE)
* Homepage: [egui_graphs](https://blitzarx1.github.io/egui_graphs)

This product depends on egui_ltreeview 0.9.0 by Leonard Schüngel:

* License: [MIT](licenses/egui_ltreeview/LICENSE)
* Homepage: [egui_ltreeview](https://github.com/LennysLounge/egui_ltreeview)

This product depends on getrandom 0.3.4 by The Rand Project Developers:

* License: [MIT](licenses/getrandom/LICENSE-MIT) OR [Apache-2.0](licenses/getrandom/LICENSE-APACHE)
* Homepage: [getrandom](https://github.com/rust-random/getrandom)

This product depends on gix 0.87.1 by Sebastian Thiel:

* License: [MIT](licenses/gitoxide/LICENSE-MIT) OR [Apache-2.0](licenses/gitoxide/LICENSE-APACHE)
* Homepage: [Gitoxide](https://github.com/GitoxideLabs/gitoxide)

This product depends on petgraph 0.8.3 by bluss and mitchmindtree:

* License: [MIT](licenses/petgraph/LICENSE-MIT) OR [Apache-2.0](licenses/petgraph/LICENSE-APACHE)
* Homepage: [petgraph](https://github.com/petgraph/petgraph)

This product depends on proc-macro2 1.0.107 by David Tolnay and Alex Crichton:

* License: [MIT](licenses/proc-macro2/LICENSE-MIT) OR [Apache-2.0](licenses/proc-macro2/LICENSE-APACHE)
* Homepage: [proc-macro2](https://github.com/dtolnay/proc-macro2)

This product depends on pulldown-cmark 0.13.4 by Raph Levien and Marcus Klaas de Vries:

* License: [MIT](licenses/pulldown-cmark/LICENSE)
* Homepage: [pulldown-cmark](https://github.com/raphlinus/pulldown-cmark)

This product depends on quote 1.0.47 by David Tolnay:

* License: [MIT](licenses/quote/LICENSE-MIT) OR [Apache-2.0](licenses/quote/LICENSE-APACHE)
* Homepage: [quote](https://github.com/dtolnay/quote)

This product depends on RMCP 3.1.2, the Rust Model Context Protocol SDK:

* License: [Upstream license and transition notice](licenses/rmcp/LICENSE)
* Declaration: the crate declares Apache-2.0; the included upstream file also preserves its MIT licensing-transition terms.
* Homepage: [Rust MCP SDK](https://github.com/modelcontextprotocol/rust-sdk)

This product depends on rustix 1.1.4 by Dan Gohman and Jakub Konka:

* License: [Apache-2.0 WITH LLVM-exception](licenses/rustix/LICENSE-Apache-2.0_WITH_LLVM-exception) OR [Apache-2.0](licenses/rustix/LICENSE-APACHE) OR [MIT](licenses/rustix/LICENSE-MIT)
* Attribution: [COPYRIGHT](licenses/rustix/COPYRIGHT)
* Homepage: [rustix](https://github.com/bytecodealliance/rustix)

This product depends on schemars 1.2.1 by Graham Esau:

* License: [MIT](licenses/schemars/LICENSE)
* Homepage: [schemars](https://github.com/GREsau/schemars)

This product depends on serde 1.0.229 by Erick Tryzelaar and David Tolnay:

* License: [MIT](licenses/serde/LICENSE-MIT) OR [Apache-2.0](licenses/serde/LICENSE-APACHE)
* Homepage: [Serde](https://serde.rs)

This product depends on serde_json 1.0.151 by Erick Tryzelaar and David Tolnay:

* License: [MIT](licenses/serde-json/LICENSE-MIT) OR [Apache-2.0](licenses/serde-json/LICENSE-APACHE)
* Homepage: [serde_json](https://github.com/serde-rs/json)

This product depends on sha2 0.11.0 by RustCrypto Developers:

* License: [MIT](licenses/rustcrypto-hashes/LICENSE-MIT) OR [Apache-2.0](licenses/rustcrypto-hashes/LICENSE-APACHE)
* Homepage: [RustCrypto hashes](https://github.com/RustCrypto/hashes)

This product depends on syn 2.0.119 by David Tolnay:

* License: [MIT](licenses/syn/LICENSE-MIT) OR [Apache-2.0](licenses/syn/LICENSE-APACHE)
* Homepage: [syn](https://github.com/dtolnay/syn)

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

Turso includes a vendored copy of crossbeam-skiplist, distributed by the Crossbeam
project developers:

* License: [MIT](licenses/turso/licenses/core/crossbeam-skiplist-mit-license.md) OR [Apache-2.0](licenses/turso/licenses/core/crossbeam-skiplist-apache-license.md)
* Homepage: [crossbeam-skiplist](https://github.com/crossbeam-rs/crossbeam)

PISCT's state-machine crate adapts Datalog nomenclature, semantic concepts, and
test scenarios from Lemmalog, Copyright (c) 2026 Jordy, under the MIT License.
The original notice and license remain with that crate; identical distribution
copies accompany this notice.

* License: [MIT](licenses/lemmalog/LICENSE-LEMMALOG)
* Attribution: [Lemmalog notice](licenses/lemmalog/NOTICE.md)
* Homepage: [Lemmalog](https://github.com/JordyZomer/lemmalog)
