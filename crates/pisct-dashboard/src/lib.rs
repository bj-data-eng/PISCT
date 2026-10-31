//! Read-only native presentation of registered PISCT workspace snapshots.
#![forbid(unsafe_code)]

mod app;
mod assembly;
mod config;
mod connection;
mod model;
mod refresh;
mod theme;
mod widgets;

#[cfg(test)]
#[path = "../tests/support/mutations.rs"]
mod test_mutations;
#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod test_support;

pub use config::{DashboardConfig, DashboardError, ErrorKind};

/// Run the native read-only dashboard on the main thread. Closing the window
/// joins its background snapshot reader before returning.
pub fn run(config: DashboardConfig) -> Result<(), DashboardError> {
    let context = egui::Context::default();
    theme::apply(&context);
    let (owner, backend) = connection::BackendOwner::start(config, context.clone())?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([760.0, 520.0]),
        renderer: eframe::Renderer::Wgpu,
        persist_window: false,
        ..Default::default()
    };
    let result = eframe::run_native_ext(
        "PISCT Dashboard",
        options,
        Some(context),
        Box::new(move |creation| {
            if let Some(state) = &creation.wgpu_render_state {
                let info = state.adapter.get_info();
                eprintln!(
                    "pisct-dashboard renderer: {:?} · {}",
                    info.backend, info.name
                );
            }
            Ok(Box::new(app::Dashboard::new(backend)))
        }),
    );
    let cleanup = owner.finish();
    cleanup?;
    result.map_err(|error| DashboardError::message(ErrorKind::Rendering, error.to_string()))
}
