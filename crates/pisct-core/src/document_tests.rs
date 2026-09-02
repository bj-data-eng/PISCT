use super::*;

fn heading(value: &str) -> Heading {
    Heading::new(value).expect("valid heading")
}

fn body(value: &str) -> MarkdownBody {
    MarkdownBody::new(value).expect("valid body")
}

fn section(value: &str, children: Vec<DocumentSection>) -> DocumentSection {
    DocumentSection::new(heading(value), body("body"), children)
}

fn document() -> PlanningDocument {
    PlanningDocument::new(
        heading("Project title"),
        vec![section(
            "First",
            vec![section("Nested", Vec::new()), section("Other", Vec::new())],
        )],
        &CoreLimits::default(),
    )
    .expect("valid document")
}

#[test]
fn headings_and_markdown_are_canonicalized() {
    assert_eq!(heading("  one\n  two ").as_str(), "one two");
    assert_eq!(body("a\r\nb\rc").as_str(), "a\nb\nc");
    assert!(Heading::new(" \t ").is_err());
    assert!(MarkdownBody::new("bad\0text").is_err());
}

#[test]
fn iso_clauses_resolve_deterministically_without_section_ids() {
    let document = document();
    assert_eq!(
        document
            .section(&ClauseNumber::parse("1.2").expect("clause"))
            .expect("section")
            .heading()
            .as_str(),
        "Other"
    );
    assert!(
        document
            .section(&ClauseNumber::parse("2").expect("clause"))
            .is_none()
    );
}

#[test]
fn stale_guarded_edits_reindex_clauses() {
    let draft = DocumentDraft::new(DraftRevision::INITIAL, document());
    let inserted = draft
        .edited(
            DraftRevision::INITIAL,
            SectionEdit::insert(None, 1, section("Inserted", Vec::new())).expect("edit"),
            &CoreLimits::default(),
        )
        .expect("edited");
    assert_eq!(
        inserted
            .document()
            .section(&ClauseNumber::parse("1").expect("clause"))
            .expect("section")
            .heading()
            .as_str(),
        "Inserted"
    );
    assert!(
        inserted
            .edited(
                DraftRevision::INITIAL,
                SectionEdit::remove(ClauseNumber::parse("1").expect("clause")),
                &CoreLimits::default(),
            )
            .is_err()
    );
}

#[test]
fn moves_preserve_subtrees_and_reject_cycles() {
    let draft = DocumentDraft::new(DraftRevision::INITIAL, document());
    let moved = draft
        .edited(
            DraftRevision::INITIAL,
            SectionEdit::move_to(ClauseNumber::parse("1.2").expect("source"), None, 2)
                .expect("move"),
            &CoreLimits::default(),
        )
        .expect("edited");
    assert_eq!(
        moved
            .document()
            .section(&ClauseNumber::parse("2").expect("clause"))
            .expect("moved section")
            .heading()
            .as_str(),
        "Other"
    );
    assert!(
        draft
            .edited(
                DraftRevision::INITIAL,
                SectionEdit::move_to(
                    ClauseNumber::parse("1").expect("source"),
                    Some(ClauseNumber::parse("1.1").expect("parent")),
                    1,
                )
                .expect("move"),
                &CoreLimits::default(),
            )
            .is_err()
    );
}

#[test]
fn limits_are_enforced_at_document_boundary() {
    let limits = CoreLimits::new(1, 1, 1, 1, 64, 1, 1, 1, 1, 1, 1).expect("limits");
    let too_many = PlanningDocument::new(
        heading("title"),
        vec![section("one", Vec::new()), section("two", Vec::new())],
        &limits,
    );
    assert_eq!(
        too_many.expect_err("too many"),
        DocumentError::TooManySections
    );
    let too_deep = PlanningDocument::new(
        heading("title"),
        vec![section("one", vec![section("two", Vec::new())])],
        &limits,
    );
    assert_eq!(
        too_deep.expect_err("too deep"),
        DocumentError::DepthExceeded
    );
}

#[test]
fn strict_wire_forms_reject_unknown_fields_and_unsorted_references() {
    let encoded = serde_json::to_value(document()).expect("serialize");
    let mut invalid = encoded.clone();
    invalid["unknown"] = serde_json::json!(true);
    assert!(serde_json::from_value::<PlanningDocument>(invalid).is_err());
    assert_eq!(
        serde_json::from_value::<PlanningDocument>(encoded).expect("deserialize"),
        document()
    );

    let revision: RevisionLocator = "P01/V01@1".parse().expect("locator");
    let references = vec![
        NamedReference::new(ReferenceName::new("z").expect("name"), revision.clone()),
        NamedReference::new(ReferenceName::new("a").expect("name"), revision),
    ];
    assert_eq!(
        NamedReferenceSet::new(references).expect_err("unsorted"),
        DocumentError::NonCanonicalReferences
    );
}
