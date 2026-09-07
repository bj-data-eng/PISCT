use crate::model::{Document, Section};
use pisct_core::{DocumentContent, DocumentSection, DocumentView, PlanningDocument};

pub(super) fn bytes(document: &Document) -> usize {
    document.address.len()
        + document.title.len()
        + document
            .sections
            .iter()
            .map(|section| section.clause.len() + section.heading.len() + section.body.len())
            .sum::<usize>()
        + document
            .notes
            .iter()
            .map(|(key, value)| key.len() + value.len())
            .sum::<usize>()
        + document
            .links
            .iter()
            .map(|link| link.label.len() + link.location.key().len())
            .sum::<usize>()
}

pub(super) fn planning(address: String, planning: &PlanningDocument) -> Document {
    let mut sections = Vec::new();
    for (position, section) in planning.sections().iter().enumerate() {
        flatten(section, (position + 1).to_string(), 1, &mut sections);
    }
    Document {
        source_lease: None,
        address,
        title: planning.title().to_string(),
        sections,
        links: Vec::new(),
        notes: Vec::new(),
    }
}

pub(super) fn view(value: &DocumentView) -> Result<Document, crate::DashboardError> {
    use pisct_core::DocumentSelection;
    let consistent = match value.selection() {
        DocumentSelection::Published(revision) => {
            value.revision() == Some(revision) && value.draft().is_none()
        }
        DocumentSelection::Accepted(path) => {
            value
                .revision()
                .is_some_and(|revision| revision.path() == path)
                && value.draft().is_none()
        }
        DocumentSelection::Draft(_) => value.revision().is_none() && value.draft().is_some(),
    };
    if !consistent {
        return Err(super::protocol(
            "document revision metadata contradicts its selection",
        ));
    }
    let address = match value.revision() {
        Some(revision) => format!("{}/{}", value.project().workspace(), revision),
        None => format!(
            "{}/{}",
            value.project().workspace(),
            value.selection().path()
        ),
    };
    match value.content() {
        DocumentContent::Document(document) => {
            if value.clause().is_some() {
                return Err(super::protocol(
                    "whole document unexpectedly carries a clause selector",
                ));
            }
            let mut rendered = planning(address, document);
            if value.revision().is_none() {
                let revision = value
                    .draft()
                    .ok_or_else(|| super::protocol("unversioned document has no draft revision"))?;
                rendered.notes.push(("Source".into(), format!("Draft revision {}. This base path opens accepted content by default; select Draft explicitly. Draft clauses are not immutable published locators.", revision.get())));
            }
            Ok(rendered)
        }
        DocumentContent::Clause(section) => {
            let locator = value
                .clause()
                .ok_or_else(|| super::protocol("clause content has no exact clause selector"))?;
            let clause = locator.to_string();
            let mut sections = Vec::new();
            flatten(section, clause, locator.depth(), &mut sections);
            Ok(Document {
                source_lease: None,
                address,
                title: section.heading().to_string(),
                sections,
                links: Vec::new(),
                notes: Vec::new(),
            })
        }
    }
}

fn flatten(section: &DocumentSection, clause: String, depth: usize, output: &mut Vec<Section>) {
    output.push(Section {
        clause: clause.clone(),
        heading: section.heading().to_string(),
        body: section.body().as_str().into(),
        depth,
    });
    for (position, child) in section.children().iter().enumerate() {
        flatten(
            child,
            format!("{clause}.{}", position + 1),
            depth + 1,
            output,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_sections_keep_authored_markdown_and_clause_order() {
        let planning_document: PlanningDocument = serde_json::from_value(serde_json::json!({
            "title":"Example","sections":[{"heading":"Parent","body":"Authored **Markdown**.","children":[{"heading":"Child","body":"Exact nested body","children":[]}]}]
        })).unwrap();
        let document = planning("alpha/P01/V01".into(), &planning_document);
        assert_eq!(
            document
                .sections
                .iter()
                .map(|section| section.clause.as_str())
                .collect::<Vec<_>>(),
            ["1", "1.1"]
        );
        assert_eq!(document.sections[0].body, "Authored **Markdown**.");
        assert_eq!(document.sections[1].body, "Exact nested body");
    }
}
