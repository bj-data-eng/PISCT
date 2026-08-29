#![forbid(unsafe_code)]

mod coordination {
    #![expect(
        dead_code,
        unused_imports,
        reason = "the conformance target embeds production internals only to rebuild raw fixture projections"
    )]

    include!("../src/coordination/mod.rs");

    pub(crate) fn synthesize_conformance_import_packet(
        project_folder: &str,
        project_path: &str,
        entries: Vec<(String, Vec<u8>)>,
    ) -> Result<Vec<(String, Vec<u8>)>, String> {
        let project = path::HierarchyPath::parse(project_path)
            .map_err(|error| format!("import fixture project path is invalid: {error}"))?;
        bootstrap::BootstrapPacket::from_entries(project_folder.to_owned(), project, entries)
            .map(|packet| packet.entries())
            .map_err(|error| format!("import fixture packet is invalid: {error}"))
    }

    pub(crate) fn count_conformance_verification_runs(
        database_path: &std::path::Path,
        target_path: &str,
        lifecycle_stage: &str,
    ) -> Result<u64, String> {
        use transaction_boundary::StoreSql as _;
        use turso::Value;

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("verification census runtime failed: {error}"))?;
        runtime.block_on(async {
            let store = store::CoordinationStore::open_isolated(database_path)
                .await
                .map_err(|error| format!("verification census open failed: {error}"))?;
            let connection = store
                .database
                .connect()
                .map_err(|error| format!("verification census connection failed: {error}"))?;
            let mut rows = connection
                .sql_query(
                    "SELECT COUNT(*)
                     FROM coordination_verification_runs verification
                     JOIN coordination_action_projection action
                       ON action.assignment_id = verification.assignment_id
                     WHERE action.target_path = ? AND action.lifecycle_stage = ?",
                    vec![
                        Value::Text(target_path.to_owned()),
                        Value::Text(lifecycle_stage.to_owned()),
                    ],
                )
                .await
                .map_err(|error| format!("verification census query failed: {error}"))?;
            let row = rows
                .next()
                .await
                .map_err(|error| format!("verification census row failed: {error}"))?
                .ok_or_else(|| "verification census returned no row".to_owned())?;
            let count = row
                .get::<i64>(0)
                .map_err(|error| format!("verification census value failed: {error}"))?;
            u64::try_from(count).map_err(|_| "verification census was negative".to_owned())
        })
    }

    pub(crate) fn conformance_digest_hex(bytes: &[u8]) -> String {
        sha256::digest_hex(bytes)
    }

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

pub(crate) use coordination::{
    CoordinationService, ToolName, conformance_digest_hex as coverage_digest_hex,
    count_conformance_verification_runs, synthesize_conformance_import_packet,
};

mod conformance;

struct TestCase {
    name: &'static str,
    ignored: bool,
    run: fn(),
}

const TESTS: [TestCase; 4] = [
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
    TestCase {
        name: "deadline",
        ignored: true,
        run: conformance::run_deadline,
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
