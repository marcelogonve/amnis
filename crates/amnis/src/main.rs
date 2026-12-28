//! Amnis, a minimalist BitTorrent client.

// A graphical application has no use for a console window on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::sync::{Arc, OnceLock, mpsc};

use amnis::{App, Lifecycle, platform, theme};
use amnis_core::{Claim, Engine, EngineConfig, Instance, Paths, Settings, TorrentSource, instance};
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
    // Anything passed on the command line is offered for download, which is
    // how the system hands over torrent files and magnet links.
    let sources: Vec<TorrentSource> = std::env::args_os()
        .skip(1)
        .filter_map(|argument| TorrentSource::from_argument(&argument))
        .collect();
    // The system starts Amnis again for every torrent that is opened. Only
    // the first one stays, and the others hand it what they were given.
    let instance = match instance::claim(&paths.data_dir, &sources) {
        Claim::First(instance) => instance,
        Claim::Forwarded => return Ok(()),
        Claim::Unresponsive => {
            platform::report_unresponsive_instance();
            anyhow::bail!("Amnis is already running, but it does not respond");
        }
    };
    let settings = Settings::load(&paths.settings_file());

    // What the system asks to open other than through the command line. It
    // may ask before there is a window, so the torrents wait in a queue, and
    // the interface is told about them once there is one to tell.
    let (opened, from_system) = mpsc::channel();
    let interface: Arc<OnceLock<egui::Context>> = Arc::default();
    platform::deliver_opened_torrents({
        let interface = interface.clone();
        move |sources| {
            if opened.send(sources).is_ok()
                && let Some(ctx) = interface.get()
            {
                ctx.request_repaint();
            }
        }
    });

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
            // Only the first one is kept, and there is only this one.
            let _ = interface.set(ctx.clone());
            instance.on_request({
                let ctx = ctx.clone();
                move || ctx.request_repaint()
            });
            let engine = Arc::new(Engine::start(
                EngineConfig::from_settings(&settings, &paths),
                move || ctx.request_repaint(),
            ));
            let mut app = App::new(engine.clone(), settings, Some(paths.settings_file()));
            if let Some(associations) = platform::associations() {
                app = app.with_associations(associations);
            }
            for source in sources {
                app.open_source(source);
            }
            Ok(Box::new(Window {
                app,
                engine,
                instance,
                from_system,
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
    instance: Instance,
    /// Torrents the system asked to open other than through the command
    /// line.
    from_system: mpsc::Receiver<Vec<TorrentSource>>,
    lifecycle: Lifecycle,
}

impl eframe::App for Window {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // This runs before every frame, and on its own while the window is
        // hidden or covered, when `ui` is not called.
        // Torrents arrive from an Amnis that was started while this one runs,
        // which may also ask for nothing but the window, and from the system.
        while let Some(sources) = self
            .instance
            .next_request()
            .or_else(|| self.from_system.try_recv().ok())
        {
            tracing::info!(torrents = sources.len(), "asked to open from outside");
            for source in sources {
                self.app.open_source(source);
            }
            self.lifecycle.show(ctx);
        }
        self.lifecycle.frame(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.show(ui);
    }

    fn on_exit(&mut self) {
        // A torrent handed over from here on would be lost. An Amnis that is
        // started now waits for this one to be gone and opens it itself.
        self.instance.stop_listening();
        // Stopping the session writes the resume data, and takes about a
        // second. The window goes first so that quitting feels immediate.
        platform::hide_window_now();
        self.engine.shutdown();
    }
}
