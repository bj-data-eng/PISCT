#![forbid(unsafe_code)]

mod coordination {
    #![expect(
        dead_code,
        unused_imports,
        reason = "the conformance target embeds production internals only to rebuild raw fixture projections"
    )]

    include!("../src/coordination/mod.rs");

    pub(crate) fn rebuild_conformance_projections(
        database_path: &std::path::Path,
    ) -> Result<(), String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("projection rebuild runtime failed: {error}"))?;
        runtime.block_on(async {
            let store = store::CoordinationStore::open_isolated(database_path)
                .await
                .map_err(|error| format!("projection rebuild open failed: {error}"))?;
            store
                .rebuild_projections()
                .await
                .map_err(|error| format!("projection rebuild failed: {error}"))
        })
    }
}

pub(crate) use coordination::{CoordinationService, ToolName};

mod conformance;

struct TestCase {
    name: &'static str,
    ignored: bool,
    run: fn(),
}

const TESTS: [TestCase; 3] = [
    TestCase {
        name: "fast",
        ignored: false,
        run: conformance::run_fast,
    },
    TestCase {
        name: "comprehensive",
        ignored: true,
        run: conformance::run_comprehensive,
    },
    TestCase {
        name: "stress",
        ignored: true,
        run: conformance::run_stress,
    },
];

fn main() {
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    if arguments.iter().any(|argument| argument == "--help") {
        println!("mcp_conformance [FILTER] [--exact] [--ignored] [--include-ignored] [--list]");
        return;
    }

    let exact = arguments.iter().any(|argument| argument == "--exact");
    let ignored_only = arguments.iter().any(|argument| argument == "--ignored");
    let include_ignored = arguments
        .iter()
        .any(|argument| argument == "--include-ignored");
    let list = arguments.iter().any(|argument| argument == "--list");
    let filter = arguments.iter().find(|argument| !argument.starts_with('-'));
    let matches = |test: &TestCase| {
        filter.is_none_or(|filter| {
            if exact {
                test.name == filter
            } else {
                test.name.contains(filter)
            }
        })
    };

    if list {
        let mut count = 0_usize;
        for test in TESTS.iter().filter(|test| matches(test)) {
            println!("{}: test", test.name);
            count += 1;
        }
        println!("\n{count} tests, 0 benchmarks");
        return;
    }

    let selected = TESTS
        .iter()
        .filter(|test| matches(test))
        .filter(|test| {
            if ignored_only {
                test.ignored
            } else {
                include_ignored || !test.ignored
            }
        })
        .collect::<Vec<_>>();
    let ignored = TESTS
        .iter()
        .filter(|test| matches(test) && test.ignored && !ignored_only && !include_ignored)
        .count();
    let filtered = TESTS.len() - selected.len() - ignored;

    println!("running {} tests", selected.len());
    let mut passed = 0_usize;
    let mut failed = Vec::new();
    for test in selected {
        print!("test {} ... ", test.name);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(test.run));
        if result.is_ok() {
            println!("ok");
            passed += 1;
        } else {
            println!("FAILED");
            failed.push(test.name);
        }
    }

    if !failed.is_empty() {
        println!("\nfailures:");
        for name in &failed {
            println!("    {name}");
        }
    }
    println!(
        "\ntest result: {}. {passed} passed; {} failed; {ignored} ignored; 0 measured; {filtered} filtered out",
        if failed.is_empty() { "ok" } else { "FAILED" },
        failed.len(),
    );
    if !failed.is_empty() {
        std::process::exit(101);
    }
}
