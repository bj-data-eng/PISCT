//! One retained background owner for independent workspace snapshot reads.

use std::{thread, time::Duration};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken as Shutdown;

use crate::{
    DashboardConfig, DashboardError, ErrorKind,
    model::{Location, Snapshot},
    refresh::LoadId,
};

#[derive(Clone)]
pub(crate) struct Interest {
    pub(crate) navigation: u64,
    pub(crate) location: Location,
    pub(crate) focused: bool,
}

#[derive(Debug)]
pub(crate) enum Event {
    Ready(u64),
    Failed { id: LoadId, message: String },
    Loaded { id: LoadId, snapshot: Box<Snapshot> },
}

pub(crate) struct Backend {
    pub(crate) interests: watch::Sender<Interest>,
    pub(crate) events: mpsc::Receiver<Event>,
    pub(crate) shutdown: Shutdown,
}

pub(crate) struct BackendOwner {
    shutdown: Shutdown,
    thread: Option<thread::JoinHandle<Result<(), DashboardError>>>,
}

impl BackendOwner {
    pub(crate) fn start(
        config: DashboardConfig,
        context: egui::Context,
    ) -> Result<(Self, Backend), DashboardError> {
        let shutdown = Shutdown::new();
        let owned_shutdown = shutdown.clone();
        let (interests, received) = watch::channel(Interest {
            navigation: 1,
            location: Location::Workspaces,
            focused: true,
        });
        let (events, received_events) = mpsc::channel(4);
        let thread = thread::Builder::new()
            .name("pisct-dashboard-reads".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .map_err(|error| DashboardError::with_source(ErrorKind::Read, error))?;
                runtime.block_on(serve(config, received, events, context, owned_shutdown))
            })
            .map_err(|error| DashboardError::with_source(ErrorKind::Read, error))?;
        Ok((
            Self {
                shutdown: shutdown.clone(),
                thread: Some(thread),
            },
            Backend {
                interests,
                events: received_events,
                shutdown,
            },
        ))
    }

    pub(crate) fn finish(mut self) -> Result<(), DashboardError> {
        self.join()
    }

    fn join(&mut self) -> Result<(), DashboardError> {
        self.shutdown.cancel();
        match self.thread.take() {
            Some(thread) => thread.join().map_err(|_| {
                DashboardError::message(ErrorKind::Shutdown, "dashboard read owner panicked")
            })?,
            None => Ok(()),
        }
    }
}

impl Drop for BackendOwner {
    fn drop(&mut self) {
        if let Err(error) = self.join() {
            eprintln!("dashboard cleanup failed: {error}");
        }
    }
}

async fn deliver(
    events: &mpsc::Sender<Event>,
    context: &egui::Context,
    shutdown: &Shutdown,
    event: Event,
) -> bool {
    let sent = tokio::select! {
        biased;
        () = shutdown.cancelled() => false,
        sent = events.send(event) => sent.is_ok(),
    };
    if sent {
        context.request_repaint();
    }
    sent
}

async fn serve(
    config: DashboardConfig,
    mut interests: watch::Receiver<Interest>,
    events: mpsc::Sender<Event>,
    context: egui::Context,
    shutdown: Shutdown,
) -> Result<(), DashboardError> {
    let mut cache = crate::assembly::Cache::new(config.content_bytes());
    if !deliver(&events, &context, &shutdown, Event::Ready(1)).await {
        return Ok(());
    }
    inspect_session_with(
        &mut interests,
        &events,
        &context,
        &shutdown,
        1,
        async |location, cancel| {
            crate::assembly::load(config.application(), location, cancel, &mut cache).await
        },
    )
    .await
}

async fn inspect_session_with<L>(
    interests: &mut watch::Receiver<Interest>,
    events: &mpsc::Sender<Event>,
    context: &egui::Context,
    shutdown: &Shutdown,
    generation: u64,
    mut read: L,
) -> Result<(), DashboardError>
where
    L: AsyncFnMut(&Location, &Shutdown) -> Result<Snapshot, DashboardError>,
{
    let mut first = true;
    'inspection: loop {
        let interest = interests.borrow_and_update().clone();
        let id = LoadId {
            navigation: interest.navigation,
            connection: generation,
        };
        let call_cancel = Shutdown::new();
        let location = if first {
            first = false;
            crate::assembly::fresh_location(&interest.location)
        } else {
            interest.location.clone()
        };
        let load = read(&location, &call_cancel);
        tokio::pin!(load);
        let deadline = tokio::time::sleep(Duration::from_secs(30));
        tokio::pin!(deadline);
        let result = loop {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => { call_cancel.cancel(); drain_read(load.await)?; return Ok(()); }
                changed = interests.changed() => {
                    if changed.is_err() { call_cancel.cancel(); drain_read(load.await)?; return Ok(()); }
                    if interests.borrow_and_update().navigation != interest.navigation {
                        call_cancel.cancel();
                        drain_read(load.await)?;
                        continue 'inspection;
                    }
                    // Focus only controls future periodic reads, not this load.
                }
                result = &mut load => break result,
                () = &mut deadline => {
                    call_cancel.cancel();
                    drain_read(load.await)?;
                    break Err(DashboardError::message(ErrorKind::Read, "Workspace read timed out; the previous view is retained"));
                }
            }
        };
        match result {
            Ok(snapshot) => {
                if !deliver(
                    events,
                    context,
                    shutdown,
                    Event::Loaded {
                        id,
                        snapshot: Box::new(snapshot),
                    },
                )
                .await
                {
                    return Ok(());
                }
            }
            Err(error) => {
                if error.kind() == ErrorKind::Shutdown {
                    return Err(error);
                }
                if !deliver(
                    events,
                    context,
                    shutdown,
                    Event::Failed {
                        id,
                        message: error.to_string(),
                    },
                )
                .await
                {
                    return Ok(());
                }
            }
        }
        loop {
            let current = interests.borrow_and_update().clone();
            if current.navigation != interest.navigation {
                break;
            }
            tokio::select! {
                () = shutdown.cancelled() => return Ok(()),
                changed = interests.changed() => {
                    if changed.is_err() { return Ok(()); }
                    if !current.focused && interests.borrow().focused {
                        break;
                    }
                }
                () = tokio::time::sleep(Duration::from_secs(2)), if current.focused => break,
            }
        }
    }
}

fn drain_read(result: Result<Snapshot, DashboardError>) -> Result<(), DashboardError> {
    if let Err(error) = result
        && error.kind() == ErrorKind::Shutdown
    {
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
