---
name: pragmatic-rust
description: Index of the 89 Pragmatic Rust Guidelines (Microsoft, M-* rule IDs) for writing, reviewing or designing Rust. Use it whenever Rust work touches public API shape, re-exports or module layout, error types, crate or workspace structure, tests, documentation, performance, unsafe/FFI, macros, or library interoperability — including code reviews, architecture questions ("should this be a separate crate?", "flat or module API?"), and issue writing — even if the user does not mention the guidelines. Cite rule IDs in findings and recommendations.
---

# Pragmatic Rust Guidelines

The guidelines below come from Microsoft's Pragmatic Rust Guidelines (MIT). The index lists every rule as one line; the full text, examples and exceptions live in the section files under `references/`. Read only the section(s) relevant to the decision in front of you — the whole document is about 140 KB, which is why it is split.

## How to use this

1. Scan the index for rules that bear on the current decision (API surface, errors, crate layout, tests, docs, performance, safety…).
2. Open the matching section file and read the rule's full text before relying on it. Exceptions and nuance live there (for example M-FOREIGN-REEXPORTS has explicit exceptions for umbrella crates and technical splits).
3. Cite the rule ID when it informs a finding, recommendation or issue (for example "violates M-SINGLE-ITEM-PATH"). The user treats these guidelines as authoritative because they reflect experienced Rust practice, so a cited rule is a strong argument — but say plainly when a rule is a recommendation rather than a hard requirement.
4. Respect precedence. Repository policy (AGENTS.md, project guides, other PISCT skills) and higher-priority instructions can be stricter than a guideline and then win — e.g. a repository that forbids all executable `unsafe` overrides guidelines that allow justified `unsafe`. Never present a guideline as if it were the repository's own policy unless the repository records adopting it.
5. Prefer turning mechanical rules into checks (lints, API-audit checks) when proposing enforcement; reserve prose guidance for judgment calls.

## Rule index

### AI Guidelines — `references/ai.md`

- **M-DESIGN-FOR-AI** — Design with AI use in mind. *(why: maximum utility from agents working in your codebase)*
- **M-NO-META-DESIGN-DOCUMENTATION** — Avoid meta design documentation. *(why: docs focused on what is relevant to users)*
- **M-RUST-SHAPED** — Rust code solves Rust problems. *(why: idiomatic code)*
- **M-SINGLE-ITEM-PATH** — Items are only visible through one path. *(why: a single, clutter-free path to each type)*
- **M-TAUTOLOGICAL-TESTS** — Tests do not assert ground truth. *(why: tests that add value, not noise)*

### Application Guidelines — `references/application.md`

- **M-APP-ERROR** — Applications may use Anyhow or derivatives. *(why: simple application-level error handling)*
- **M-MIMALLOC-APPS** — Use mimalloc for apps. *(why: significant performance at no cost)*
- **M-TARGET-CPU** — Applications target highest viable target-cpu. *(why: fleet performance)*

### Correctness Guidelines — `references/correctness.md`

- **M-PANIC-CONTINUATION** — Panic continuation is last resort. *(why: state integrity and freedom from subtle bugs)*
- **M-PANIC-IS-STOP** — Panic means 'stop the program'. *(why: soundness and predictability)*
- **M-PANIC-MESSAGE** — Custom panics have a helpful message. *(why: faster bug diagnosis)*
- **M-PANIC-ON-BUG** — Detected programming bugs are panics, not errors. *(why: tractable error handling and runtime consistency)*
- **M-UNSAFE-IMPLIES-UB** — Unsafe implies undefined behavior. *(why: semantic consistency without warning fatigue)*
- **M-UNSAFE** — Unsafe needs reason, should be avoided. *(why: memory safety and a minimal attack surface)*
- **M-UNSOUND** — All code must be sound. *(why: predictable runtime behavior free of bugs and incompatibilities)*

### Documentation — `references/documentation.md`

- **M-CANONICAL-DOCS** — Documentation has canonical sections. *(why: established Rust documentation practices)*
- **M-DOC-INLINE** — Mark `pub use` items with `#[doc(inline)]`. *(why: re-exported items that fit in with their siblings)*
- **M-FIRST-DOC-SENTENCE** — First sentence is one line; approx. 15 words. *(why: easily skimmable API docs)*
- **M-MODULE-DOCS** — Has comprehensive module documentation. *(why: easy API docs navigation)*

### FFI Guidelines — `references/ffi.md`

- **M-FFI-NAMING** — FFI crates follow established naming conventions. *(why: immediately recognizable crate roles across projects)*
- **M-FFI-TRANSLATES** — Business logic belongs in core crates, FFI only translates. *(why: maximal safe code and a clean separation of concerns)*
- **M-ISOLATE-DLL-STATE** — Isolate DLL state between FFI libraries. *(why: data integrity and defined behavior across DLL boundaries)*

### Macros Guidelines — `references/macros.md`

- **M-EXAMPLE-OVER-PROC** — Prefer 'macros by example' over proc macros. *(why: easy macro inspection and fast compilation)*
- **M-MACRO-HELPERS** — Third party items come from hidden `_private` module. *(why: predictable compilation)*
- **M-MACRO-LAST-RESORT** — Macros are a last resort. *(why: minimal complexity)*
- **M-MACRO-MAIN-CRATE** — Macros assume main crate. *(why: simple macro logic)*
- **M-MACROS-DONT-LIE** — Macros don't lie about signatures. *(why: clarity for users and LLMs)*
- **M-PROC-IMPL** — Proc macros should have separate impl crate incl. tests. *(why: thoroughly testable proc macros)*
- **M-PROC-IMPLIED-ITEMS** — Proc macros don't produce implied or hidden items. *(why: clear errors and correct hygiene and visibility)*

### Performance Guidelines — `references/performance.md`

- **M-ASYNC-STACK-SIZE** — Hot `async` functions reduce stack size. *(why: small async stack sizes and low memcpy overhead)*
- **M-AVOID-INDIRECTION** — Nested type hierarchies should avoid needless indirection. *(why: fast, cache-friendly memory access)*
- **M-BOX-DST** — Use boxed slices and strings for immutable owned sequences. *(why: low memory consumption and good cache utilization)*
- **M-FAST-HASHER** — Use a fast hasher where possible. *(why: hashing performance)*
- **M-HOTPATH** — Identify, profile, optimize the hot path early. *(why: high-performance code)*
- **M-INITIAL-CAPACITY** — Collections are created with sufficient initial capacity. *(why: efficient collection creation)*
- **M-LOG-OVERHEAD** — Library telemetry does not tank performance. *(why: low-overhead telemetry during diagnosis)*
- **M-MEM-REUSE** — Reuse allocations where possible. *(why: low allocation overhead and fast hot paths)*
- **M-SHRINK-TO-FIT** — Shrink collections to fit after building. *(why: a minimal memory footprint)*
- **M-THROUGHPUT** — Optimize for throughput, avoid empty cycles. *(why: COGS savings at scale)*
- **M-YIELD-POINTS** — Long-running tasks should have yield points. *(why: fair CPU time for all tasks)*

### Project Guidelines — `references/project.md`

- **M-CARGO-WORKSPACE** — Common settings come from the workspace Cargo.toml. *(why: consistent, maintainable project configuration)*
- **M-CRATES-FLAT-FOLDER** — All crates are siblings in one folder. *(why: simple project navigation and a standard Rust layout)*
- **M-CRATES-IN-WORKSPACE** — The workspace lists and versions all crates. *(why: simple inter-crate dependencies and debugging)*
- **M-LATEST-EDITION** — New crates target latest edition. *(why: access to the latest Rust features)*
- **M-MSRV** — MSRV is conservatively updated. *(why: modern features with stability for users)*

### Universal Guidelines — `references/universal.md`

- **M-DOCUMENTED-MAGIC** — Magic values are documented. *(why: maintainability and safe refactoring)*
- **M-LINT-OVERRIDE-EXPECT** — Lint overrides should use `#[expect]`. *(why: a current, tidy lint set)*
- **M-LOG-STRUCTURED** — Use structured logging with message templates. *(why: low-cost logging with strong filtering)*
- **M-PUBLIC-DEBUG** — Public types are Debug. *(why: easy debugging without leaking sensitive data)*
- **M-PUBLIC-DISPLAY** — Public types meant to be read are Display. *(why: usability)*
- **M-REGULAR-FN** — Prefer regular over associated functions. *(why: readability)*
- **M-SHORT-NAMES** — Names of items are short. *(why: idiomatic code)*
- **M-SMALLER-CRATES** — If in doubt, split the crate. *(why: fast compile times and good modularity)*
- **M-STATIC-VERIFICATION** — Use static verification. *(why: consistency and freedom from common issues)*
- **M-UPSTREAM-GUIDELINES** — Follow the upstream guidelines. *(why: a codebase that reflects community lessons and does not surprise users or contributors)*
- **M-WEASEL-WORDS** — Names are free of weasel words. *(why: readability)*

### Libraries / Building Guidelines — `references/libraries-building.md`

- **M-FEATURES-ADDITIVE** — Features are additive. *(why: reliable compilation in large, complex projects)*
- **M-OOBE** — Libraries work out of the box. *(why: easy adoption across the Rust ecosystem)*
- **M-SYS-CRATES** — Native `-sys` crates compile without dependencies. *(why: libraries that just work on all platforms)*

### Libraries / Interoperability Guidelines — `references/libraries-interoperability.md`

- **M-DONT-LEAK-TYPES** — Don't leak external types. *(why: stable APIs and low long-term maintenance cost)*
- **M-ESCAPE-HATCHES** — Native escape hatches. *(why: workarounds for unsupported use cases until alternatives exist)*
- **M-FOREIGN-REEXPORTS** — Items come from their original crate. *(why: unambiguous type identity)*
- **M-IMPL-ASREF** — Accept `impl AsRef<>` where feasible. *(why: flexibility for callers to use their own types)*
- **M-IMPL-IO** — Accept `impl 'IO'` where feasible ('sans IO'). *(why: business logic untangled from I/O, with N*M composability)*
- **M-IMPL-RANGEBOUNDS** — Accept `impl RangeBounds<>` where feasible. *(why: flexibility and clarity when specifying ranges)*
- **M-TYPES-SEND** — Types are Send. *(why: use in Tokio and behind runtime abstractions)*

### Libraries / Resilience Guidelines — `references/libraries-resilience.md`

- **M-AVOID-STATICS** — Avoid statics. *(why: consistency and correctness across crate versions)*
- **M-BUILD-RESULT** — Builders validate in final `.build()`. *(why: clean builder error handling)*
- **M-INTEGRATION-TESTS** — Integration tests live under `tests/`. *(why: clean code files)*
- **M-LOG-NOT-PRINT** — Production code uses telemetry, not println. *(why: diagnostics available where they are needed)*
- **M-MOCKABLE-SYSCALLS** — I/O and system calls are mockable. *(why: testable edge cases that are otherwise hard to evoke)*
- **M-NO-GLOB-REEXPORTS** — Don't glob re-export items. *(why: a deliberate public surface)*
- **M-STRONG-TYPES-GUARD** — Newtypes guard their invariants. *(why: centralized correctness invariants)*
- **M-STRONG-TYPES** — Use the proper type family. *(why: the right data and safety invariants, at the right time)*
- **M-TEST-UTIL** — Test utilities are feature gated. *(why: production builds that cannot bypass safety checks)*

### Libraries / UX Guidelines — `references/libraries-ux.md`

- **M-ASYNC-FN** — Functions are `async` over returning a Future. *(why: simpler code and easier-to-understand APIs)*
- **M-AVOID-WRAPPERS** — Avoid smart pointers and wrappers in APIs. *(why: low cognitive load and ergonomic APIs)*
- **M-BALANCED-MODULES** — Modules are balanced in size and scope. *(why: discoverable functionality and clear API usage)*
- **M-COLLECTION-TRAITS** — Collections implement the appropriate iter traits. *(why: composable collections)*
- **M-DI-HIERARCHY** — Prefer types over generics, generics over dyn traits. *(why: composable patterns and freedom from design lock-in)*
- **M-ERRORS-CANONICAL-STRUCTS** — Errors are canonical structs. *(why: harmonized error types and consistent error handling)*
- **M-ESSENTIAL-FN-INHERENT** — Essential functionality should be inherent. *(why: easily discoverable essential functionality)*
- **M-FROM-ERROR** — Canonical error conversion uses `From`, not `map_err`. *(why: idiomatic error handling)*
- **M-INIT-BUILDER** — Complex type construction has builders. *(why: future-proof type construction in complex scenarios)*
- **M-INIT-CASCADED** — Complex type initialization hierarchies are cascaded. *(why: construction free of parameter mix-ups)*
- **M-NO-PRELUDE** — Don't define preludes. *(why: a clean namespace and reliable downstream builds)*
- **M-PARAMETER-CONSISTENCY** — Parameter ordering is consistent. *(why: low development friction)*
- **M-SERVICES-CLONE** — Services are Clone. *(why: composable sharing of common services)*
- **M-SIMPLE-ABSTRACTIONS** — Abstractions don't visibly nest. *(why: low cognitive load and a good out-of-the-box UX)*
