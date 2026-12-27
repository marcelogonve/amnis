//! Amnis, a minimalist BitTorrent client.

// A graphical application has no use for a console window on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::sync::Arc;

use amnis::{App, Lifecycle, platform, theme};
use amnis_core::{Engine, EngineConfig, Paths, Settings, TorrentSource};
use anyhow::Context as _;
use eframe::egui;
use tracing_subscriber::EnvFilter;

/// Environment variable that sets the log filter, for example `amnis=debug`.
const LOG_ENV: &str = "AMNIS_LOG";

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env(LOG_ENV).unwrap_or_else(|_| EnvFilter::new("warn,amnis=info")),
        )
        .with_writer(std::io::stderr)
        .init();

    let paths = Paths::resolve()?;
    paths.ensure()?;
    let settings = Settings::load(&paths.settings_file());
    // Anything passed on the command line is offered for download, which is
    // how the system hands over torrent files and magnet links.
    let sources: Vec<TorrentSource> = std::env::args()
        .skip(1)
        .filter_map(|argument| TorrentSource::parse(&argument))
        .collect();

    let options = eframe::NativeOptions {
        viewport: platform::viewport(),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        "Amnis",
        options,
        Box::new(move |creation| {
            theme::install(&creation.egui_ctx);
            platform::prepare_to_run_without_window();
            let ctx = creation.egui_ctx.clone();
            let engine = Arc::new(Engine::start(
                EngineConfig::from_settings(&settings, &paths),
                move || ctx.request_repaint(),
            ));
            let mut app = App::new(engine.clone(), settings, Some(paths.settings_file()));
            for source in sources {
                app.open_source(source);
            }
            Ok(Box::new(Window {
                app,
                engine,
                lifecycle: Lifecycle::for_platform(),
            }))
        }),
    )
    .map_err(|error| anyhow::anyhow!("{error}"))
    .context("the window could not be created")
}

/// Connects the application to the native window.
struct Window {
    app: App,
    engine: Arc<Engine>,
    lifecycle: Lifecycle,
}

impl eframe::App for Window {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // This runs before every frame, and on its own while the window is
        // hidden or covered, when `ui` is not called.
        self.lifecycle.frame(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.show(ui);
    }

    fn on_exit(&mut self) {
        // Stopping the session writes the resume data, and takes about a
        // second. The window goes first so that quitting feels immediate.
        platform::hide_window_now();
        self.engine.shutdown();
    }
}
