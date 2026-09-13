//! Lossy ledger display models only: no mutation input or persisted authority.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use pisct_ledger::NavigationQuery;

pub(crate) type ChoiceFilters =
    BTreeMap<pisct_ledger::ColumnKey, BTreeSet<pisct_ledger::ProgressValue>>;

#[derive(Clone, Debug)]
pub(crate) enum Location {
    Workspaces,
    Workspace(String),
    Ledger {
        workspace: String,
        address: String,
        request: Arc<NavigationQuery>,
        filters: ChoiceFilters,
    },
}

impl Location {
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Workspaces => "workspaces".into(),
            Self::Workspace(workspace) => format!("{workspace}/"),
            Self::Ledger {
                workspace, address, ..
            } => format!("{workspace}/{address}"),
        }
    }
    pub(crate) fn workspace(&self) -> &str {
        match self {
            Self::Workspaces => "",
            Self::Workspace(workspace) | Self::Ledger { workspace, .. } => workspace,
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
    pub(crate) location: Option<Location>,
    pub(crate) children: Vec<NavigationNode>,
}

/// Historical values carry their own type; current schemas cannot reinterpret them.
#[derive(Clone, Debug)]
pub(crate) enum ExactValue {
    Text(String),
    Scalar(String),
}

#[derive(Clone, Debug)]
pub(crate) struct ExactField {
    pub(crate) key: String,
    pub(crate) value: ExactValue,
}

#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub(crate) address: String,
    pub(crate) cells: Vec<String>,
    pub(crate) read: Link,
}

#[derive(Clone, Debug)]
pub(crate) struct ProgressGroup {
    pub(crate) column: pisct_ledger::ColumnKey,
    pub(crate) values: Vec<(pisct_ledger::ProgressValue, usize)>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Table {
    pub(crate) title: String,
    pub(crate) address: String,
    pub(crate) columns: Vec<String>,
    pub(crate) rows: Vec<Row>,
    pub(crate) choice_columns: Vec<bool>,
    pub(crate) total_rows: usize,
    pub(crate) progress: Vec<ProgressGroup>,
    pub(crate) next: Option<Link>,
    pub(crate) filters: ChoiceFilters,
    pub(crate) first_page: Option<Location>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Snapshot {
    pub(crate) source_lease: Option<crate::assembly::SourceLease>,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) navigation: Vec<NavigationNode>,
    pub(crate) root_navigation: Option<Vec<NavigationNode>>,
    pub(crate) navigation_parent: Option<String>,
    pub(crate) table: Option<Table>,
    pub(crate) exact_fields: Option<Vec<ExactField>>,
    pub(crate) activity: Vec<(String, String)>,
    pub(crate) links: Vec<Link>,
    pub(crate) source_bytes: usize,
}
