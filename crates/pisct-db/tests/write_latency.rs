//! Manual observations, not a timing gate or a claim about other machines.

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use pisct_db::{Database, DocumentBody, FactKey, FactTuple, InputFact, RelationName, Revision};

const SAMPLES: usize = 8;
const DOCUMENT_BYTES: usize = 1024;
static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(1);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "pisct-db-write-latency-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create a new isolated measurement directory");
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove only the owned measurement directory");
    }
}

fn report(case: &str, phase: &str, samples: &[Duration]) {
    let mut ordered = samples.to_vec();
    ordered.sort_unstable();
    println!(
        "case={case} phase={phase} samples={} min_ms={:.3} median_upper_ms={:.3} max_ms={:.3}",
        ordered.len(),
        ordered[0].as_secs_f64() * 1000.0,
        ordered[ordered.len() / 2].as_secs_f64() * 1000.0,
        ordered[ordered.len() - 1].as_secs_f64() * 1000.0,
    );
}

#[tokio::test]
#[ignore = "manual file-backed latency observation; no timing acceptance threshold"]
async fn prepared_file_backed_writes_report_apply_upper_bounds() {
    println!(
        "platform={}-{} debug_assertions={} samples_per_case={SAMPLES}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        cfg!(debug_assertions),
    );
    println!(
        "whole_apply_upper_bound includes binding validation, uncontended local connection \
         mutex, query-only switch/verification, BEGIN IMMEDIATE, revision CAS, DML, COMMIT, \
         and return; excludes database startup, snapshot preparation, batch construction, \
         and post-commit verification. It is not an exact acquired-to-committed interval."
    );
    println!(
        "Each case starts with a fresh file-backed multiprocess-WAL database. Samples \
         append to that database without a warmup or concurrent contender. Preparation \
         includes the growing authoritative snapshot; its timer is separate."
    );

    for (case, fact_count, document_count) in [
        ("one_fact", 1, 0),
        ("128_facts", 128, 0),
        ("64_facts_64_documents", 64, 64),
    ] {
        let fixture = Fixture::new();
        let database = Database::open(fixture.0.join("state.db"))
            .await
            .expect("open isolated file-backed database");
        let mut prepare_times = Vec::with_capacity(SAMPLES);
        let mut apply_times = Vec::with_capacity(SAMPLES);
        let mut expected_facts = Vec::new();
        let mut expected_documents = Vec::new();

        println!(
            "case={case} mutations_per_sample={} fact_tuple_bytes=8 \
             document_bytes={DOCUMENT_BYTES} document_creates_per_sample={document_count}",
            fact_count + document_count,
        );

        for sample in 0..SAMPLES {
            let started = Instant::now();
            let preparation = database.prepare().await.expect("capture preparation");
            prepare_times.push(started.elapsed());
            let captured_revision = preparation.snapshot().revision().get();
            let mut batch = preparation.write_batch();

            for index in 0..fact_count {
                let ordinal = u64::try_from(sample * fact_count + index)
                    .expect("bounded measurement ordinal");
                let fact = InputFact::new(
                    FactKey::new(
                        RelationName::new("measurement.fact").expect("valid relation"),
                        FactTuple::new(ordinal.to_be_bytes()),
                    ),
                    None,
                );
                expected_facts.push(fact.clone());
                batch.assert_fact(fact).expect("insert unique assertion");
            }
            for _ in 0..document_count {
                let create = preparation
                    .prepare_document(DocumentBody::new(vec![b'x'; DOCUMENT_BYTES]))
                    .expect("allocate in the exact preparation");
                batch.create_document(create).expect("insert document");
            }

            let started = Instant::now();
            let result = database.apply(&batch).await.expect("commit prepared batch");
            apply_times.push(started.elapsed());

            // Correctness checks are outside all write timing. Their expected
            // counts, fact bytes, and document bodies come from the fixture.
            assert_eq!(
                result.inserted_fact_count(),
                u64::try_from(fact_count).expect("bounded assertion count"),
            );
            assert_eq!(result.retracted_fact_count(), 0);
            assert_eq!(result.created_documents().len(), document_count);
            assert!(result.revised_documents().is_empty());
            assert!(result.created_entities().is_empty());
            expected_documents.extend(
                result
                    .created_documents()
                    .iter()
                    .map(|document| document.document_id()),
            );
            let snapshot = database.snapshot().await.expect("read committed state");
            assert_eq!(snapshot.revision().get(), captured_revision + 1);
            assert_eq!(snapshot.input_facts().len(), (sample + 1) * fact_count);
            for fact in &expected_facts {
                assert!(snapshot.input_facts().contains(fact));
            }
            for id in &expected_documents {
                let document = snapshot
                    .document_revision(*id, Revision::INITIAL)
                    .expect("each committed exact document remains readable");
                assert_eq!(document.body().as_bytes(), vec![b'x'; DOCUMENT_BYTES]);
            }
        }

        report(case, "snapshot_preparation", &prepare_times);
        report(case, "whole_apply_upper_bound", &apply_times);
        drop(database);
        drop(fixture);
    }
}
