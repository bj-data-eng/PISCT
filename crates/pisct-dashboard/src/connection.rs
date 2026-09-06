//! One retained background owner. It attaches; it never creates a host.

use pisct_host::inspection;
use pisct_mcp::{ClientConfig, ClientLimits, Shutdown};
use std::{thread, time::Duration};
use tokio::sync::{mpsc, watch};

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
    Connected(u64),
    Waiting(String),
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
                    .map_err(|error| DashboardError::with_source(ErrorKind::Connection, error))?;
                runtime.block_on(serve(config, received, events, context, owned_shutdown))
            })
            .map_err(|error| DashboardError::with_source(ErrorKind::Connection, error))?;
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
    let mut generation = 0_u64;
    let mut cache = crate::assembly::Cache::new(config.content_bytes());
    let protocol_config = ClientConfig::new("pisct-dashboard", env!("CARGO_PKG_VERSION"))
        .and_then(|value| {
            ClientLimits::new(config.frame_bytes(), 4).map(|limits| value.with_limits(limits))
        })
        .map_err(|error| DashboardError::with_source(ErrorKind::Configuration, error))?;
    while !shutdown.is_cancelled() {
        let authority = match config.authority() {
            Ok(authority) => authority,
            Err(_) if config.containing_directory_is_missing() => {
                if !deliver(
                    &events,
                    &context,
                    &shutdown,
                    Event::Waiting("Waiting for PISCT host".into()),
                )
                .await
                {
                    break;
                }
                tokio::select! { () = shutdown.cancelled() => break, () = tokio::time::sleep(Duration::from_secs(2)) => {} }
                continue;
            }
            Err(error) => {
                if !deliver(
                    &events,
                    &context,
                    &shutdown,
                    Event::Waiting(format!("Connection configuration failed: {error}")),
                )
                .await
                {
                    break;
                }
                tokio::select! { () = shutdown.cancelled() => break, () = tokio::time::sleep(Duration::from_secs(2)) => {} }
                continue;
            }
        };
        let connection = pisct_runtime::connect_existing(
            pisct_runtime::RuntimeConfig::new(authority),
            shutdown.cancelled(),
        )
        .await;
        let stream = match connection {
            Ok(stream) => stream,
            Err(_) if shutdown.is_cancelled() => break,
            Err(error) => {
                let message = if error.kind() == pisct_runtime::ErrorKind::Unavailable {
                    "Waiting for PISCT host".into()
                } else {
                    format!(
                        "Connection failed ({:?}/{:?}): {error}",
                        error.kind(),
                        error.phase()
                    )
                };
                if !deliver(&events, &context, &shutdown, Event::Waiting(message)).await {
                    break;
                }
                tokio::select! { () = shutdown.cancelled() => break, () = tokio::time::sleep(Duration::from_secs(2)) => {} }
                continue;
            }
        };
        let (reader, writer) = tokio::io::split(stream);
        let session_shutdown = Shutdown::new();
        let connect = pisct_mcp::Client::connect_io(
            protocol_config.clone(),
            reader,
            writer,
            session_shutdown.clone(),
        );
        tokio::pin!(connect);
        let protocol = tokio::select! {
            biased;
            () = shutdown.cancelled() => { session_shutdown.cancel(); let _ = connect.await; break; }
            result = &mut connect => result,
            () = tokio::time::sleep(Duration::from_secs(10)) => { session_shutdown.cancel(); let _ = connect.await; if !deliver(&events, &context, &shutdown, Event::Waiting("MCP discovery timed out".into())).await { break; } continue; }
        };
        let protocol = match protocol {
            Ok(client) => client,
            Err(error) => {
                if !deliver(
                    &events,
                    &context,
                    &shutdown,
                    Event::Waiting(format!(
                        "MCP connection failed ({:?}): {error}",
                        error.kind()
                    )),
                )
                .await
                {
                    break;
                }
                tokio::select! { () = shutdown.cancelled() => break, () = tokio::time::sleep(Duration::from_secs(2)) => {} }
                continue;
            }
        };
        generation = generation.checked_add(1).ok_or_else(|| {
            DashboardError::message(ErrorKind::ResourceLimit, "connection generation exhausted")
        })?;
        let client = inspection::Client::new(protocol);
        if !deliver(&events, &context, &shutdown, Event::Connected(generation)).await {
            client
                .shutdown()
                .await
                .map_err(|error| DashboardError::with_source(ErrorKind::Shutdown, error))?;
            break;
        }
        cache.begin_connection();
        let result = inspect_session(
            &client,
            &mut interests,
            &events,
            &context,
            &shutdown,
            generation,
            &mut cache,
        )
        .await;
        session_shutdown.cancel();
        let cleanup = client
            .shutdown()
            .await
            .map_err(|error| DashboardError::with_source(ErrorKind::Shutdown, error));
        let failure = finish_session(result, cleanup, shutdown.is_cancelled())?;
        if shutdown.is_cancelled() {
            break;
        }
        if let Some(message) = failure {
            if !deliver(&events, &context, &shutdown, Event::Waiting(message)).await {
                break;
            }
            tokio::select! { () = shutdown.cancelled() => break, () = tokio::time::sleep(Duration::from_secs(2)) => {} }
        }
    }
    Ok(())
}

fn finish_session(
    inspection: Result<(), DashboardError>,
    cleanup: Result<pisct_mcp::ServeExit, DashboardError>,
    shutdown_requested: bool,
) -> Result<Option<String>, DashboardError> {
    if shutdown_requested {
        cleanup?;
        return Ok(None);
    }
    Ok(inspection.err().map(|error| error.to_string()).or_else(|| {
        cleanup
            .err()
            .map(|error| format!("Connection closed: {error}"))
    }))
}

async fn inspect_session(
    client: &inspection::Client,
    interests: &mut watch::Receiver<Interest>,
    events: &mpsc::Sender<Event>,
    context: &egui::Context,
    shutdown: &Shutdown,
    generation: u64,
    cache: &mut crate::assembly::Cache,
) -> Result<(), DashboardError> {
    inspect_session_with(
        interests,
        events,
        context,
        shutdown,
        generation,
        async |location, cancel| crate::assembly::load(client, location, cancel, cache).await,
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
                () = shutdown.cancelled() => { call_cancel.cancel(); return Ok(()); }
                changed = interests.changed() => {
                    if changed.is_err() { call_cancel.cancel(); return Ok(()); }
                    if interests.borrow_and_update().navigation != interest.navigation {
                        call_cancel.cancel();
                        continue 'inspection;
                    }
                    // Focus only controls future periodic reads, not this load.
                }
                result = &mut load => break result,
                () = &mut deadline => {
                    call_cancel.cancel();
                    break Err(DashboardError::message(ErrorKind::Connection, "Inspection timed out; reconnecting"));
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
                if matches!(error.kind(), ErrorKind::Connection | ErrorKind::Protocol) {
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

#[cfg(test)]
mod tests;
