//! Lossy display models only: no wire decoding, mutation input, or persisted authority.

use crate::assembly::Request;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) enum Location {
    Workspaces,
    Workspace(String),
    Planning {
        workspace: String,
        path: String,
        source: Source,
    },
    Read {
        workspace: String,
        address: String,
        request: Arc<Request>,
    },
    Repository {
        workspace: String,
        name: String,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Source {
    #[default]
    Accepted,
    Draft,
    Candidate,
}

impl Location {
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Workspaces => "workspaces".into(),
            Self::Workspace(workspace) => format!("{workspace}/"),
            Self::Planning {
                workspace,
                path,
                source,
            } => format!("{workspace}/{path}/{source:?}"),
            Self::Read {
                workspace, address, ..
            } => format!("{workspace}/{address}"),
            Self::Repository { workspace, name } => format!("{workspace}/repository/{name}"),
        }
    }
    pub(crate) fn workspace(&self) -> &str {
        match self {
            Self::Workspaces => "",
            Self::Workspace(workspace)
            | Self::Planning { workspace, .. }
            | Self::Read { workspace, .. }
            | Self::Repository { workspace, .. } => workspace,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Link {
    pub(crate) label: String,
    pub(crate) location: Location,
}

#[derive(Clone, Debug)]
pub(crate) struct NavigationNode {
    pub(crate) _source_lease: Option<crate::assembly::SourceLease>,
    pub(crate) children_loaded: bool,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) location: Location,
    pub(crate) children: Vec<NavigationNode>,
}

#[derive(Clone, Debug)]
pub(crate) struct Section {
    pub(crate) clause: String,
    pub(crate) heading: String,
    pub(crate) body: String,
    pub(crate) depth: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct Document {
    pub(crate) source_lease: Option<crate::assembly::SourceLease>,
    pub(crate) address: String,
    pub(crate) title: String,
    pub(crate) sections: Vec<Section>,
    pub(crate) links: Vec<Link>,
    pub(crate) notes: Vec<(String, String)>,
}

impl Document {
    /// Compares visible content and stable link addresses for scroll retention.
    /// Allocation, source leases, and hidden request payloads do not determine
    /// whether replacing a snapshot should reposition the viewport.
    pub(crate) fn same_scroll_content(&self, other: &Self) -> bool {
        self.address == other.address
            && self.title == other.title
            && self.sections.len() == other.sections.len()
            && self
                .sections
                .iter()
                .zip(&other.sections)
                .all(|(left, right)| {
                    left.clause == right.clause
                        && left.heading == right.heading
                        && left.body == right.body
                        && left.depth == right.depth
                })
            && self.links.len() == other.links.len()
            && self.links.iter().zip(&other.links).all(|(left, right)| {
                left.label == right.label && left.location.key() == right.location.key()
            })
            && self.notes == other.notes
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Diagram {
    pub(crate) sequence: String,
    pub(crate) nodes: Vec<(String, String)>,
    pub(crate) edges: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub(crate) address: String,
    pub(crate) cells: Vec<String>,
    pub(crate) read: Link,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Table {
    pub(crate) title: String,
    pub(crate) address: String,
    pub(crate) columns: Vec<String>,
    pub(crate) rows: Vec<Row>,
    pub(crate) progress: Vec<(String, String)>,
    pub(crate) next: Option<Link>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Snapshot {
    pub(crate) source_lease: Option<crate::assembly::SourceLease>,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) navigation: Vec<NavigationNode>,
    pub(crate) navigation_parent: Option<String>,
    pub(crate) documents: Vec<Arc<Document>>,
    pub(crate) diagrams: Vec<Diagram>,
    pub(crate) table: Option<Table>,
    pub(crate) activity: Vec<(String, String)>,
    pub(crate) links: Vec<Link>,
    pub(crate) source_bytes: usize,
}
