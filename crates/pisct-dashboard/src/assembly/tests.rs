//! Behavior against the real isolated host, never display-model-only fixtures.
use crate::test_support as fixture;

use super::*;
use crate::model::Source;
use fixture::{Fixture, WORKSPACE};
use serde_json::json;
use std::time::Duration;

fn planning(path: &str, source: Source) -> Location {
    Location::Planning {
        workspace: WORKSPACE.to_owned(),
        path: path.to_owned(),
        source,
    }
}

fn authority_bytes(state: &std::path::Path) -> Vec<Vec<u8>> {
    [".runtime.lock", ".runtime.json"]
        .into_iter()
        .map(|suffix| std::fs::read(format!("{}{suffix}", state.display())).unwrap())
        .collect()
}

fn bodies(snapshot: &crate::model::Snapshot) -> String {
    snapshot
        .documents
        .iter()
        .flat_map(|document| &document.sections)
        .map(|section| section.body.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn accepted_draft_candidate_role_and_exact_clause_reads_never_exchange_their_sources() {
    tokio::time::timeout(Duration::from_secs(45), async {
        let directory = tempfile::tempdir().unwrap();
        let state = directory.path().canonicalize().unwrap().join("state.db");
        let fixture = Fixture::start(&state).await;
        let seed = fixture.seed().await;
        let client = fixture.inspection().await;
        let sidecars = authority_bytes(&state);
        let cancellation = pisct_mcp::Shutdown::new();
        let mut cache = Cache::new(64 * 1024 * 1024);
        let accepted = load(
            &client,
            &planning("P01", Source::Accepted),
            &cancellation,
            &mut cache,
        )
        .await
        .unwrap();
        assert!(bodies(&accepted).contains("Accepted fixture content for P01."));
        assert!(!bodies(&accepted).contains("Frozen candidate proposal"));
        let draft = load(
            &client,
            &planning("P01", Source::Draft),
            &cancellation,
            &mut cache,
        )
        .await
        .unwrap();
        assert!(bodies(&draft).contains("Newer mutable draft"));
        let candidate = load(
            &client,
            &planning("P01", Source::Candidate),
            &cancellation,
            &mut cache,
        )
        .await
        .unwrap();
        assert!(bodies(&candidate).contains("Frozen candidate proposal"));
        assert!(!bodies(&candidate).contains("Newer mutable draft"));
        let role = address(&format!("{WORKSPACE}/{}", seed.frozen_attempt), "").unwrap();
        let frozen = load(&client, &role, &cancellation, &mut cache)
            .await
            .unwrap();
        assert!(bodies(&frozen).contains("Frozen candidate proposal"));
        assert!(!bodies(&frozen).contains("Newer mutable draft"));
        let clause = address(&format!("{WORKSPACE}/P01/I03/V01@2.1"), "").unwrap();
        let exact = load(&client, &clause, &cancellation, &mut cache)
            .await
            .unwrap();
        assert_eq!(exact.documents.len(), 1);
        assert_eq!(
            exact.documents[0].address,
            format!("{WORKSPACE}/P01/I03/V01")
        );
        assert_eq!(exact.documents[0].sections.len(), 1);
        assert_eq!(exact.documents[0].sections[0].clause, "2.1");
        assert_eq!(
            exact.documents[0].sections[0].body,
            "This exact nested clause is addressable."
        );
        let other = Location::Planning {
            workspace: fixture::OTHER_WORKSPACE.into(),
            path: "P01".into(),
            source: Source::Accepted,
        };
        let other = load(&client, &other, &cancellation, &mut cache)
            .await
            .unwrap();
        assert_eq!(other.documents[0].title, "Other workspace identity");
        assert!(
            other.documents[0]
                .address
                .starts_with(fixture::OTHER_WORKSPACE)
        );
        let repeated = load(
            &client,
            &planning("P01", Source::Accepted),
            &cancellation,
            &mut cache,
        )
        .await
        .unwrap();
        assert_eq!(repeated.documents[0].title, "Native dashboard evidence");
        assert_eq!(
            fixture.status(&seed.project).await["snapshot"]["epoch"],
            seed.epoch
        );
        assert_eq!(
            authority_bytes(&state),
            sidecars,
            "inspection cannot rewrite authority sidecars"
        );
        let role_identity = json!({"workspace":WORKSPACE,"attempt":seed.frozen_attempt});
        let context = fixture.read("read", "role", role_identity.clone()).await;
        let subject = seed.frozen_attempt.rsplit_once('/').unwrap().0;
        fixture.success("action", &json!({"op":"submit_role","request":{
            "role":role_identity,"epoch":context["epoch"],
            "outcome":{"kind":"review","value":{"verdict":"changes_requested","findings":[{
                "number":1,"kind":"planning","severity":"blocking","subject":subject,
                "text":"The frozen proposal needs an explicit boundary.\n\nKeep this exact finding readable."
            }]}}
        }})).await;
        let returned = load(&client, &role, &cancellation, &mut cache).await.unwrap();
        assert!(returned.activity.iter().any(|(label,text)| label.starts_with("Finding 1") && text == "The frozen proposal needs an explicit boundary.\n\nKeep this exact finding readable."));
        assert!(returned.activity.iter().any(|(label,text)| label == "Current disposition" && text.starts_with("Terminal")));
        assert!(bodies(&returned).contains("Frozen candidate proposal"));
        assert!(!bodies(&returned).contains("Newer mutable draft"));
        client.shutdown().await.unwrap();
        fixture.shutdown().await;
    })
    .await
    .expect("all source selections and owned cleanup complete");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_ledger_pages_preserve_all_388_typed_rows_and_stale_continuations_fail() {
    tokio::time::timeout(Duration::from_secs(45), async {
        let directory = tempfile::tempdir().unwrap();
        let state = directory.path().canonicalize().unwrap().join("state.db");
        let fixture = Fixture::start(&state).await;
        let seed = fixture.seed().await;
        let client = fixture.inspection().await;
        let cancellation = pisct_mcp::Shutdown::new();
        let mut cache = Cache::new(64 * 1024 * 1024);
        let original = address(&format!("{WORKSPACE}/L01"), "").unwrap();
        let mut location = original.clone();
        let mut observed = Vec::new();
        let mut stale = None;
        let mut progress = Vec::new();
        let mut pages = 0;
        loop {
            let snapshot = load(&client, &location, &cancellation, &mut cache)
                .await
                .unwrap();
            let table = snapshot
                .table
                .expect("ledger address exposes a typed table");
            assert_eq!(
                table.columns,
                [
                    "Observed case",
                    "Evidence detail",
                    "Expected",
                    "Priority",
                    "Reference",
                    "Status"
                ]
            );
            if pages == 0 {
                stale = table.next.as_ref().map(|link| link.location.clone());
                progress = table.progress.clone();
            }
            observed.extend(table.rows);
            pages += 1;
            if let Some(next) = table.next {
                location = next.location;
            } else {
                break;
            }
            assert!(pages <= 13, "bounded continuation makes progress");
        }
        assert!(pages > 1);
        assert_eq!(observed.len(), 388);
        assert_eq!(
            progress
                .into_iter()
                .collect::<std::collections::BTreeMap<_, _>>(),
            [
                ("expected = false".to_owned(), "194".to_owned()),
                ("expected = true".to_owned(), "194".to_owned()),
                ("status = closed".to_owned(), "129".to_owned()),
                ("status = investigating".to_owned(), "129".to_owned()),
                ("status = open".to_owned(), "130".to_owned()),
            ]
            .into_iter()
            .collect(),
            "exact owner-derived Boolean and choice progress"
        );
        for (index, observed) in observed.iter().enumerate() {
            assert_eq!(
                observed.address,
                format!("{WORKSPACE}/L01/D{:02}/V01", index + 1)
            );
            assert_eq!(
                observed.cells,
                [
                    format!("Case {index:03} — typed navigation"),
                    format!("Detail for {index}; exact \"quotes\", Unicode λ, and a \\ separator."),
                    index.is_multiple_of(2).to_string(),
                    (index % 5).to_string(),
                    format!("parity/cases.rs#case-{index:03}"),
                    ["open", "investigating", "closed"][index % 3].to_owned(),
                ]
            );
        }
        let first = fixture
            .read(
                "read",
                "defect",
                json!({"path":{"ledger":seed.ledger["path"],"path":"D01"},"revision":null}),
            )
            .await;
        let mut replacement = fixture::row(0);
        replacement[0]["value"]["value"] = json!("Updated after a returned continuation");
        let applied = fixture.success("ledger", &json!({"op":"apply_batch","request":{
            "guard":seed.ledger_guard,"ledger":seed.ledger,"definition":null,
            "mutations":[{"operation":"replace","target":first["revision"],"row":replacement}]
        }})).await;
        let stale = load(
            &client,
            &stale.expect("first page continuation"),
            &cancellation,
            &mut cache,
        )
        .await
        .unwrap_err();
        assert_eq!(stale.kind(), crate::ErrorKind::Inspection);
        let fresh = load(&client, &original, &cancellation, &mut cache)
            .await
            .unwrap();
        let fresh = fresh.table.unwrap();
        assert_eq!(
            fresh.rows[0].cells[0],
            "Updated after a returned continuation"
        );
        assert_eq!(fresh.rows[0].address, format!("{WORKSPACE}/L01/D01/V02"));
        assert_ne!(applied["guard"], seed.ledger_guard);
        assert_eq!(
            fixture.status(&seed.project).await["snapshot"]["epoch"],
            seed.epoch
        );
        client.shutdown().await.unwrap();
        fixture.shutdown().await;
    })
    .await
    .expect("full ledger journey and owned cleanup complete");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_accepted_initiative_is_one_ordered_document_with_exact_clauses_and_cycle_edges() {
    tokio::time::timeout(Duration::from_secs(45), async {
        let directory = tempfile::tempdir().unwrap();
        let state = directory.path().canonicalize().unwrap().join("state.db");
        let fixture = Fixture::start(&state).await;
        let seed = fixture.seed().await;
        let client = fixture.inspection().await;
        let cancellation = pisct_mcp::Shutdown::new();
        let mut cache = Cache::new(64 * 1024 * 1024);
        let snapshot = load(
            &client,
            &planning("P01/I03", Source::Accepted),
            &cancellation,
            &mut cache,
        )
        .await
        .unwrap();
        let expected = [
            "P01/I03/V01",
            "P01/I03/S02/V01",
            "P01/I03/S02/C02/V01",
            "P01/I03/S02/C02/T03/V02",
            // Its revised predecessor advances this dependency-bound task too.
            "P01/I03/S02/C02/T08/V02",
            "P01/I03/S02/C07/V01",
            "P01/I03/S02/C07/T04/V01",
        ];
        assert_eq!(
            snapshot
                .documents
                .iter()
                .map(|document| document.address.clone())
                .collect::<Vec<_>>(),
            expected.map(|path| format!("{WORKSPACE}/{path}"))
        );
        assert!(snapshot.documents.iter().all(|document| {
            document
                .sections
                .iter()
                .any(|section| section.clause == "2.1" && section.depth == 2)
        }));
        assert_eq!(snapshot.diagrams.len(), 1);
        assert_eq!(
            snapshot.diagrams[0].edges,
            vec![(
                format!("{WORKSPACE}/P01/I03/S02/C02"),
                format!("{WORKSPACE}/P01/I03/S02/C07")
            )]
        );
        assert_eq!(
            fixture.status(&seed.project).await["snapshot"]["epoch"],
            seed.epoch
        );
        client.shutdown().await.unwrap();
        fixture.shutdown().await;
    })
    .await
    .expect("fixture and bounded assembly completed");
}
