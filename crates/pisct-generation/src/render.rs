use std::collections::BTreeSet;

use pisct_core::{
    ClauseNumber, DocumentSection, GenerationPlanning, GitSelector, LineageKind, PlanningDocument,
    PlanningPath, RevisionLocator, RevisionPath,
};

use crate::{GeneratedMarkdown, GenerationError, GenerationLimits};

const WARNING: &str =
    "> Generated from accepted PISCT planning. Do not edit; regeneration overwrites this file.\n\n";

/// Renders a complete core-owned accepted snapshot as deterministic Markdown.
///
/// This function performs no I/O and does not mutate its input or any authority.
/// Only selected revisions become main document blocks. Historical documents
/// contribute exactly the named-reference clause subtrees needed by the appendix.
/// The output limit counts all encoded UTF-8 bytes, including generated framing.
pub fn render(
    planning: &GenerationPlanning,
    limits: &GenerationLimits,
) -> Result<GeneratedMarkdown, GenerationError> {
    let mut output = Output::new(limits);
    output.push(WARNING)?;
    let selected = planning
        .selection()
        .iter()
        .map(|(_, revision)| *revision)
        .collect::<BTreeSet<_>>();
    for (index, (path, revision)) in planning.selection().iter().enumerate() {
        if index > 0 {
            output.push("---\n\n")?;
        }
        let source = find_document(planning.documents(), *revision)?;
        document(&mut output, *revision, source)?;
        relationships(&mut output, planning, *path, *revision, &selected)?;
    }
    historical_appendix(
        &mut output,
        planning.documents(),
        planning
            .references()
            .as_slice()
            .iter()
            .filter(|reference| !selected.contains(&reference.target().revision()))
            .map(|reference| reference.target().clone())
            .collect(),
    )?;
    Ok(GeneratedMarkdown {
        markdown: output.text,
        document_count: planning.selection().len(),
    })
}

struct Output {
    text: String,
    limit: usize,
}

impl Output {
    fn new(limits: &GenerationLimits) -> Self {
        Self {
            text: String::new(),
            limit: limits.max_output_bytes(),
        }
    }

    fn push(&mut self, value: &str) -> Result<(), GenerationError> {
        if self
            .text
            .len()
            .checked_add(value.len())
            .is_none_or(|len| len > self.limit)
        {
            return Err(GenerationError::output_limit(self.limit));
        }
        self.text
            .try_reserve(value.len())
            .map_err(|_| GenerationError::allocation_failed())?;
        self.text.push_str(value);
        Ok(())
    }

    fn label(&mut self, value: &str) -> Result<(), GenerationError> {
        // Plain-text labels must not become Markdown or HTML syntax. Authored
        // Markdown bodies bypass this presentation escape intentionally.
        for character in value.chars() {
            match character {
                '&' => self.push("&amp;")?,
                '<' => self.push("&lt;")?,
                '>' => self.push("&gt;")?,
                '\\' | '`' | '*' | '_' | '{' | '}' | '[' | ']' | '(' | ')' | '#' | '+' | '-'
                | '.' | '!' | '|' | '~' | '^' | '=' => {
                    self.push("\\")?;
                    self.push(character.encode_utf8(&mut [0; 4]))?;
                }
                _ => self.push(character.encode_utf8(&mut [0; 4]))?,
            }
        }
        Ok(())
    }

    fn anchor(&mut self, id: &str) -> Result<(), GenerationError> {
        self.push("<a id=\"")?;
        self.push(id)?;
        self.push("\"></a>\n\n")
    }

    fn revision_link(
        &mut self,
        revision: RevisionPath,
        selected: &BTreeSet<RevisionPath>,
    ) -> Result<(), GenerationError> {
        if selected.contains(&revision) {
            self.push(&format!("[`{revision}`](#{})", document_anchor(revision)))
        } else {
            // Lineage may point to history not otherwise needed by this export.
            // Preserve that exact address without fabricating an in-file link.
            self.push(&format!("`{revision}`"))
        }
    }
}

fn document_anchor(revision: RevisionPath) -> String {
    format!(
        "pisct-{}",
        revision.to_string().to_ascii_lowercase().replace('/', "-")
    )
}

fn clause_anchor(revision: RevisionPath, clause: &ClauseNumber) -> String {
    format!(
        "{}-clause-{}",
        document_anchor(revision),
        clause.to_string().replace('.', "-")
    )
}

fn find_document(
    documents: &[(RevisionPath, PlanningDocument)],
    revision: RevisionPath,
) -> Result<&PlanningDocument, GenerationError> {
    documents
        .binary_search_by_key(&revision, |(revision, _)| *revision)
        .ok()
        .map(|index| &documents[index].1)
        .ok_or_else(GenerationError::snapshot_inconsistent)
}

fn document(
    output: &mut Output,
    revision: RevisionPath,
    document: &PlanningDocument,
) -> Result<(), GenerationError> {
    output.anchor(&document_anchor(revision))?;
    output.push("# ")?;
    output.label(document.title().as_str())?;
    output.push(&format!("\n\n*`{revision}`*\n\n"))?;
    sections(output, revision, document.sections(), &mut Vec::new())
}

fn sections(
    output: &mut Output,
    revision: RevisionPath,
    nodes: &[DocumentSection],
    numbers: &mut Vec<u32>,
) -> Result<(), GenerationError> {
    for (index, node) in nodes.iter().enumerate() {
        let number =
            u32::try_from(index + 1).map_err(|_| GenerationError::snapshot_inconsistent())?;
        numbers.push(number);
        section(output, revision, node, numbers)?;
        numbers.pop();
    }
    Ok(())
}

fn section(
    output: &mut Output,
    revision: RevisionPath,
    node: &DocumentSection,
    numbers: &mut Vec<u32>,
) -> Result<(), GenerationError> {
    let clause = ClauseNumber::new(numbers.iter().copied())
        .map_err(|_| GenerationError::snapshot_inconsistent())?;
    output.anchor(&clause_anchor(revision, &clause))?;
    output.push(&"#".repeat((numbers.len() + 1).min(6)))?;
    output.push(&format!(" {clause} "))?;
    output.label(node.heading().as_str())?;
    output.push("\n\n")?;
    let body = node.body().as_str();
    if !body.is_empty() {
        output.push(body)?;
        if !body.ends_with('\n') {
            output.push("\n\n")?;
        } else if !body.ends_with("\n\n") {
            output.push("\n")?;
        }
    }
    sections(output, revision, node.children(), numbers)
}

fn relationships(
    output: &mut Output,
    planning: &GenerationPlanning,
    path: PlanningPath,
    revision: RevisionPath,
    selected: &BTreeSet<RevisionPath>,
) -> Result<(), GenerationError> {
    let mut edges = planning
        .dependencies()
        .iter()
        .filter(|edge| edge.predecessor().path().parent() == Some(path))
        .peekable();
    if edges.peek().is_some() {
        output.push("**Generated dependencies (predecessor → dependent)**\n\n")?;
        for edge in edges {
            output.push("- ")?;
            output.revision_link(edge.predecessor(), selected)?;
            output.push(" → ")?;
            output.revision_link(edge.dependent(), selected)?;
            output.push("\n")?;
        }
        output.push("\n")?;
    }
    let scopes = planning
        .scopes()
        .binary_search_by_key(&revision, |(revision, _)| *revision)
        .ok()
        .map(|index| planning.scopes()[index].1.as_ref())
        .ok_or_else(GenerationError::snapshot_inconsistent)?;
    if !scopes.is_empty() {
        output.push("**Generated repository scopes**\n\n")?;
        for scope in scopes {
            output.push("- ")?;
            output.label(scope.repository().as_str())?;
            match scope.selector() {
                GitSelector::EntireRepository => output.push(" — entire repository")?,
                GitSelector::Exact(path) => {
                    output.push(" — exact file: ")?;
                    output.label(path.as_str())?;
                }
                GitSelector::Subtree(path) => {
                    output.push(" — subtree: ")?;
                    output.label(path.as_str())?;
                }
            }
            output.push("\n")?;
        }
        output.push("\n")?;
    }
    if matches!(path, PlanningPath::Project(_)) {
        if !planning.references().is_empty() {
            output.push("**Generated named references**\n\n")?;
            for reference in planning.references().as_slice() {
                output.push("- ")?;
                output.label(reference.name().as_str())?;
                let target = reference.target();
                output.push(&format!(
                    " → [`{target}`](#{})\n",
                    clause_anchor(target.revision(), target.clause())
                ))?;
            }
            output.push("\n")?;
        }
        lineage(output, planning.lineage(), selected)?;
    }
    Ok(())
}

fn lineage(
    output: &mut Output,
    edges: &[pisct_core::Lineage],
    selected: &BTreeSet<RevisionPath>,
) -> Result<(), GenerationError> {
    if !edges.is_empty() {
        output.push("**Generated lineage (older source → newer target)**\n\n")?;
        for edge in edges {
            output.push("- ")?;
            output.revision_link(edge.source(), selected)?;
            output.push(" → ")?;
            output.revision_link(edge.target(), selected)?;
            output.push(" — ")?;
            output.push(match edge.kind() {
                LineageKind::Supersedes => "supersedes",
                LineageKind::Reopens => "reopens",
                LineageKind::Remediates => "remediates",
                LineageKind::SplitFrom => "split from",
                LineageKind::MergedFrom => "merged from",
            })?;
            output.push("\n")?;
        }
        output.push("\n")?;
    }
    Ok(())
}

fn historical_appendix(
    output: &mut Output,
    documents: &[(RevisionPath, PlanningDocument)],
    mut targets: Vec<RevisionLocator>,
) -> Result<(), GenerationError> {
    if targets.is_empty() {
        return Ok(());
    }
    targets.sort();
    targets.dedup();
    output.push("---\n\n# Historical reference clauses\n\nThese immutable reference targets are not current selected planning.\n\n")?;
    let mut previous_root: Option<RevisionLocator> = None;
    for target in targets {
        // Canonical locators put parents before descendants. Once a requested
        // parent subtree is included, its descendant anchors already exist.
        if previous_root.as_ref().is_some_and(|parent| {
            parent.revision() == target.revision()
                && parent.clause().depth() <= target.clause().depth()
                && parent
                    .clause()
                    .components()
                    .zip(target.clause().components())
                    .all(|(left, right)| left == right)
        }) {
            continue;
        }
        let doc = find_document(documents, target.revision())?;
        let node = doc
            .section(target.clause())
            .ok_or_else(GenerationError::snapshot_inconsistent)?;
        output.push(&format!("**Historical reference: `{target}`**\n\n"))?;
        section(
            output,
            target.revision(),
            node,
            &mut target.clause().components().collect(),
        )?;
        previous_root = Some(target);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
