//! Opt-in Metal raster baselines, separate from portable semantic widget tests.

use std::sync::Arc;

use egui_kittest::{Harness, SnapshotOptions, SnapshotResults, kittest::Queryable};

use super::WidgetState;
use crate::model::{Diagram, Document, Link, Row, Section, Snapshot, Table};

fn link(label: &str, address: &str) -> Link {
    Link {
        label: label.into(),
        location: crate::assembly::address(address, "sample").expect("canonical fixture address"),
    }
}

fn document() -> Snapshot {
    Snapshot {
        documents: vec![Arc::new(Document {
            source_lease: None,
            address: "sample/P01/V01".into(),
            title: "Local planning, clearly connected".into(),
            sections: vec![
                Section {
                    clause: "1".into(),
                    heading: "Purpose".into(),
                    body: "Keep **accepted intent**, dependencies, and evidence in one readable place. This view is *read-only*: selecting or copying text never changes the plan.\n\n- Follow a [canonical sequence](P01/I01/S01).\n- Inspect the exact revision `P01/V01@1`.\n- Open [external documentation](https://example.test/docs) only by clicking.\n\n> Authored Markdown remains continuous; nothing is hidden behind a collapsed heading.".into(),
                    depth: 1,
                },
                Section {
                    clause: "2".into(),
                    heading: "Contract and evidence".into(),
                    body: "A small Rust example:\n\n```rust\nfn read_only() -> &'static str {\n    \"No authority is acquired by the dashboard\"\n}\n```\n\n| View | Source |\n| --- | --- |\n| Document | Published revision |\n| Dependencies | Accepted sequence |\n| Issues | Ledger row |\n\n[Return to purpose](#1)".into(),
                    depth: 1,
                },
            ],
            links: vec![link("Open accepted sequence", "P01/I01/S01")],
            notes: vec![("Source".into(), "Published revision · P01/V01".into())],
        })],
        ..Default::default()
    }
}

fn graph() -> Snapshot {
    let path = |code| format!("sample/P01/I01/S01/C{code:02}");
    let nodes = [
        (1, "Establish authority"),
        (2, "Attach read client"),
        (3, "Render documents"),
        (4, "Verify composition"),
    ]
    .into_iter()
    .map(|(code, title)| {
        let path = path(code);
        crate::assembly::address(&path, "sample").expect("canonical cycle");
        (path, title.into())
    })
    .collect();
    Snapshot {
        diagrams: vec![Diagram {
            sequence: "sample/P01/I01/S01".into(),
            nodes,
            edges: [(1, 2), (1, 3), (2, 4), (3, 4)]
                .into_iter()
                .map(|(from, to)| (path(from), path(to)))
                .collect(),
        }],
        ..Default::default()
    }
}

fn ledger() -> Snapshot {
    let rows = [
        (
            "L01/D01/V01",
            "Preserve selected text on refresh",
            "Resolved",
            "P01/I01",
            "Verified",
        ),
        (
            "L01/D02/V01",
            "Keep graph coordinates deterministic",
            "Resolved",
            "P01/I01/S01",
            "Verified",
        ),
        (
            "L01/D03/V01",
            "Expose every exact row address",
            "Open",
            "P01/I01/S01/C04",
            "Review",
        ),
        (
            "L01/D04/V01",
            "Block remote image assets",
            "Resolved",
            "P01/I01/S01/C03",
            "Verified",
        ),
    ]
    .into_iter()
    .map(|(address, title, state, owner, evidence)| Row {
        address: format!("sample/{address}"),
        cells: [title, state, owner, evidence]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        read: link("Read exact row", address),
    })
    .collect();
    Snapshot {
        table: Some(Table {
            title: "Issues and verification".into(),
            address: "sample/L01".into(),
            columns: ["Summary", "State", "Owner", "Evidence"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            rows,
            progress: vec![(
                "P01/I01".into(),
                "3 of 4 resolved · 1 awaiting review".into(),
            )],
            next: None,
        }),
        ..Default::default()
    }
}

fn metal_setup() -> eframe::egui_wgpu::WgpuSetup {
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = eframe::wgpu::Backends::METAL;
    setup.native_adapter_selector = Some(Arc::new(|adapters, _| {
        let adapter = adapters
            .iter()
            .find(|adapter| adapter.get_info().backend == eframe::wgpu::Backend::Metal)
            .ok_or_else(|| "the opt-in visual fixture requires a Metal adapter".to_owned())?;
        eprintln!("Widget fixture renderer: {:?}", adapter.get_info());
        Ok(adapter.clone())
    }));
    eframe::egui_wgpu::WgpuSetup::CreateNew(setup)
}

#[test]
#[ignore = "requires Apple Metal; run explicitly and inspect new PNGs before updating baselines"]
fn native_metal_light_and_dark_widget_baselines() {
    let mut results = SnapshotResults::new();
    for (theme_name, theme) in [("light", egui::Theme::Light), ("dark", egui::Theme::Dark)] {
        for (view, snapshot, expected) in [
            ("document", document(), "2 Contract and evidence"),
            ("graph", graph(), "Cycles"),
            ("ledger", ledger(), "Owner progress"),
        ] {
            let mut widgets = WidgetState::default();
            let mut harness = Harness::builder()
                .with_size(egui::vec2(1280.0, 800.0))
                .with_pixels_per_point(1.0)
                .with_theme(theme)
                .with_options(SnapshotOptions::new().threshold(0.6).max_failed_pixels(0))
                .wgpu_setup(metal_setup())
                .build_ui(|ui| {
                    ui.horizontal(|ui| {
                        ui.heading("PISCT");
                        ui.label("Read-only widget fixture · curated sample");
                    });
                    ui.separator();
                    widgets.show(ui, &snapshot, "sample", view, "");
                });
            // egui_graphs requests repaint every frame even for a fixed layout;
            // capture a bounded, warmed frame instead of waiting for UI idleness.
            harness.run_steps(4);
            harness.get_by_label(expected);
            if view == "document" {
                let rect = harness.get_by_label("A small Rust example:").rect();
                let start = egui::pos2(rect.left() + 2.0, rect.center().y);
                let end = egui::pos2(rect.right() - 2.0, rect.center().y);
                harness.hover_at(start);
                harness.drag_at(start);
                harness.step();
                harness.hover_at(end);
                harness.step();
                harness.drop_at(end);
                harness.run_steps(2);
                assert!(
                    harness
                        .ctx
                        .plugin::<egui::text_selection::LabelSelectionState>()
                        .lock()
                        .has_selection()
                );
            }
            results.add(harness.try_snapshot(format!("widgets_{view}_{theme_name}_metal")));
        }
    }
    results.unwrap();
}
