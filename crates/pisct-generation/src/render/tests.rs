use pisct_core::{CoreLimits, DocumentSection, Heading, MarkdownBody};

use super::*;

fn section(heading: &str, body: &str, children: Vec<DocumentSection>) -> DocumentSection {
    DocumentSection::new(
        Heading::new(heading).unwrap(),
        MarkdownBody::new(body).unwrap(),
        children,
    )
}

#[test]
fn document_retains_clauses_escapes_labels_and_preserves_authored_markdown() {
    let doc = PlanningDocument::new(
        Heading::new("Café *search* & <notes>").unwrap(),
        vec![
            section(
                "Intent [source]",
                "Preserve **authored** Markdown.\n\n```rust\nlet x = 1;\n```\n",
                vec![section("1. detail", "Nested body.", vec![])],
            ),
            section("Second", "Body.", vec![]),
        ],
        &CoreLimits::default(),
    )
    .unwrap();
    let mut output = Output::new(&GenerationLimits::default());
    document(&mut output, "P07/I03/V02".parse().unwrap(), &doc).unwrap();
    assert_eq!(
        output.text,
        include_str!("../../tests/fixtures/document.md")
    );
}

#[test]
fn bounded_output_accepts_n_bytes_and_rejects_n_plus_one_without_appending() {
    let mut output = Output::new(&GenerationLimits::new(4).unwrap());
    output.push("éé").unwrap();
    assert_eq!(output.text, "éé");
    let error = output.push("x").unwrap_err();
    assert_eq!(error.kind(), crate::GenerationErrorKind::OutputLimit);
    assert_eq!(error.limit(), Some(4));
    assert_eq!(output.text, "éé");
}

#[test]
fn zero_limit_is_rejected_and_default_is_sixty_four_mebibytes() {
    assert_eq!(
        GenerationLimits::new(0).unwrap_err().kind(),
        crate::GenerationErrorKind::InvalidLimit
    );
    assert_eq!(
        GenerationLimits::default().max_output_bytes(),
        64 * 1024 * 1024
    );
}

#[test]
fn deep_clauses_retain_original_numbers_at_markdown_h6() {
    let mut node = section("Leaf", "Innermost.", vec![]);
    for _ in 1..8 {
        node = section("Level", "", vec![node]);
    }
    let doc = PlanningDocument::new(
        Heading::new("Deep").unwrap(),
        vec![node],
        &CoreLimits::default(),
    )
    .unwrap();
    let mut output = Output::new(&GenerationLimits::default());
    document(&mut output, "P01/V01".parse().unwrap(), &doc).unwrap();
    let headings = output
        .text
        .lines()
        .filter(|line| line.starts_with('#'))
        .collect::<Vec<_>>();
    assert_eq!(
        headings,
        [
            "# Deep",
            "## 1 Level",
            "### 1.1 Level",
            "#### 1.1.1 Level",
            "##### 1.1.1.1 Level",
            "###### 1.1.1.1.1 Level",
            "###### 1.1.1.1.1.1 Level",
            "###### 1.1.1.1.1.1.1 Level",
            "###### 1.1.1.1.1.1.1.1 Leaf",
        ]
    );
}

#[test]
fn historical_aliases_and_nested_targets_render_only_one_exact_subtree() {
    let revision = "P01/V01".parse().unwrap();
    let doc = PlanningDocument::new(
        Heading::new("Old project").unwrap(),
        vec![
            section(
                "Unreferenced",
                "Do not include this unrelated historical body.",
                vec![],
            ),
            section(
                "Referenced",
                "Old reference body.",
                vec![section("Nested", "Nested reference.", vec![])],
            ),
        ],
        &CoreLimits::default(),
    )
    .unwrap();
    let mut output = Output::new(&GenerationLimits::default());
    historical_appendix(
        &mut output,
        &[(revision, doc)],
        vec![
            "P01/V01@2.1".parse().unwrap(),
            "P01/V01@2".parse().unwrap(),
            "P01/V01@2".parse().unwrap(),
        ],
    )
    .unwrap();
    assert_eq!(
        output.text,
        include_str!("../../tests/fixtures/historical.md")
    );
}

#[test]
fn missing_historical_clause_fails_instead_of_emitting_a_false_complete_document() {
    let doc = PlanningDocument::new(
        Heading::new("Project").unwrap(),
        vec![section("Only clause", "Body.", vec![])],
        &CoreLimits::default(),
    )
    .unwrap();
    for target in ["P01/V01@2", "P01/V02@1"] {
        let mut output = Output::new(&GenerationLimits::default());
        let error = historical_appendix(
            &mut output,
            &[("P01/V01".parse().unwrap(), doc.clone())],
            vec![target.parse().unwrap()],
        )
        .unwrap_err();
        assert_eq!(
            error.kind(),
            crate::GenerationErrorKind::SnapshotInconsistent
        );
    }
}

#[test]
fn lineage_preserves_direction_and_does_not_link_to_unincluded_history() {
    use pisct_core::{Lineage, ProjectRevision};
    let old = "P01/I01/V01".parse().unwrap();
    let new = "P01/I01/V02".parse().unwrap();
    let other = "P01/I02/V01".parse().unwrap();
    let selected = [new, other].into_iter().collect();
    let cases = [
        (LineageKind::Supersedes, new, "supersedes"),
        (LineageKind::Reopens, new, "reopens"),
        (LineageKind::Remediates, other, "remediates"),
        (LineageKind::SplitFrom, other, "split from"),
        (LineageKind::MergedFrom, other, "merged from"),
    ];
    for (kind, target, label) in cases {
        let edge = Lineage::new(kind, old, target, ProjectRevision::new(2).unwrap()).unwrap();
        let mut output = Output::new(&GenerationLimits::default());
        lineage(&mut output, &[edge], &selected).unwrap();
        let target_link = if target == new {
            "[`P01/I01/V02`](#pisct-p01-i01-v02)"
        } else {
            "[`P01/I02/V01`](#pisct-p01-i02-v01)"
        };
        assert_eq!(
            output.text,
            format!(
                "**Generated lineage (older source → newer target)**\n\n- `P01/I01/V01` → {target_link} — {label}\n\n"
            )
        );
    }
}

#[test]
fn label_escaping_counts_expanded_utf8_bytes_in_the_output_budget() {
    let mut output = Output::new(&GenerationLimits::new(9).unwrap());
    output.label("<猫").unwrap();
    assert_eq!(output.text, "&lt;猫");
    output.label("*").unwrap();
    assert_eq!(output.text, "&lt;猫\\*");
    assert_eq!(output.text.len(), 9);
    assert_eq!(
        output.label("x").unwrap_err().kind(),
        crate::GenerationErrorKind::OutputLimit
    );
}
