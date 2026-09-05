use super::*;

pub(super) enum Request {
    Command {
        context: HostExecutionContext,
        command: Box<Command>,
        response: oneshot::Sender<Result<CommandResult>>,
    },
    Query {
        query: Query,
        response: oneshot::Sender<Result<QueryResult>>,
    },
    Navigation {
        query: Box<crate::NavigationQuery>,
        response: oneshot::Sender<Result<crate::NavigationResult>>,
    },
    Generation {
        query: Box<crate::GenerationSnapshotQuery>,
        response: oneshot::Sender<Result<crate::GenerationSnapshot>>,
    },
}

impl Request {
    pub(super) fn reject_fail_closed(self) {
        match self {
            Self::Command { response, .. } => {
                let _ = response.send(Err(owner_unavailable()));
            }
            Self::Query { response, .. } => {
                let _ = response.send(Err(owner_unavailable()));
            }
            Self::Navigation { response, .. } => {
                let _ = response.send(Err(owner_unavailable()));
            }
            Self::Generation { response, .. } => {
                let _ = response.send(Err(owner_unavailable()));
            }
        }
    }
}
