//! A stand-in engine and sample data shared by the interface tests.

// Each test binary uses a different part of this module.
#![allow(dead_code)]

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use amnis::{App, associations::Associations, theme};
use amnis_core::{
    Backend, Command, EngineState, Event, FileEntry, PeerCounts, Settings, Snapshot, ThemeChoice,
    TorrentId, TorrentInfo, TorrentSnapshot, TorrentStatus,
};
use eframe::egui;
use egui_kittest::Harness;

/// A backend that shows whatever it is told to and records what it is asked.
#[derive(Default)]
pub struct FakeBackend {
    snapshot: Mutex<Arc<Snapshot>>,
    commands: Mutex<Vec<Command>>,
    events: Mutex<Vec<Event>>,
}

impl FakeBackend {
    pub fn showing(snapshot: Snapshot) -> Arc<Self> {
        let backend = Self::default();
        backend.set_snapshot(snapshot);
        Arc::new(backend)
    }

    pub fn set_snapshot(&self, snapshot: Snapshot) {
        *self.snapshot.lock().expect("snapshot lock") = Arc::new(snapshot);
    }

    /// Queues an event for the interface to pick up on its next frame.
    pub fn emit(&self, event: Event) {
        self.events.lock().expect("events lock").push(event);
    }

    /// Takes the commands sent since the last call.
    pub fn take_commands(&self) -> Vec<Command> {
        std::mem::take(&mut *self.commands.lock().expect("commands lock"))
    }
}

impl Backend for FakeBackend {
    fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.lock().expect("snapshot lock").clone()
    }

    fn send(&self, command: Command) {
        self.commands.lock().expect("commands lock").push(command);
    }

    fn poll_events(&self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().expect("events lock"))
    }
}

/// A system that is told to open torrents with Amnis, or that cannot be
/// told.
pub struct FakeAssociations {
    /// What the system has been told, also seen by the test.
    pub enabled: Arc<AtomicBool>,
    /// Whether telling it fails.
    pub refuses: bool,
}

impl FakeAssociations {
    /// The switch a test can look at, and the system it belongs to.
    pub fn new(refuses: bool) -> (Arc<AtomicBool>, Box<Self>) {
        let enabled = Arc::new(AtomicBool::new(false));
        let associations = Self {
            enabled: enabled.clone(),
            refuses,
        };
        (enabled, Box::new(associations))
    }
}

impl Associations for FakeAssociations {
    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    fn set_enabled(&mut self, enabled: bool) -> anyhow::Result<()> {
        anyhow::ensure!(!self.refuses, "access is denied");
        self.enabled.store(enabled, Ordering::Relaxed);
        Ok(())
    }

    fn note(&self) -> &'static str {
        "If Windows keeps using another app, choose Amnis under Default apps."
    }
}

/// The application as the native window hosts it.
pub struct Window(pub App);

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.show(ui);
    }
}

/// The default window size, in points.
pub const WINDOW_SIZE: egui::Vec2 = egui::vec2(960.0, 640.0);

/// The settings every test starts from.
pub fn settings(theme_choice: ThemeChoice) -> Settings {
    Settings {
        download_dir: "/home/ada/Downloads".into(),
        theme: theme_choice,
        ..Settings::default()
    }
}

/// A harness around an [`App`] connected to `backend`, at the default size.
pub fn harness(backend: Arc<FakeBackend>, theme_choice: ThemeChoice) -> Harness<'static, Window> {
    harness_for(App::new(backend, settings(theme_choice), None), WINDOW_SIZE)
}

/// A harness around `app` in a window of `size` points.
///
/// The toolbar is laid out the same way on every platform, so that tests
/// and images do not depend on where they are produced.
pub fn harness_for(app: App, size: egui::Vec2) -> Harness<'static, Window> {
    build(app.with_integrated_title_bar(false), size)
}

/// Like [`harness_for`], with the toolbar laid out inside the title bar as
/// it is on macOS. The window buttons themselves belong to the system and
/// are not part of what is drawn.
pub fn harness_with_title_bar(app: App, size: egui::Vec2) -> Harness<'static, Window> {
    build(app.with_integrated_title_bar(true), size)
}

fn build(app: App, size: egui::Vec2) -> Harness<'static, Window> {
    Harness::builder()
        .with_size(size)
        .with_pixels_per_point(2.0)
        .build_eframe(|creation| {
            theme::install(&creation.egui_ctx);
            Window(app)
        })
}

/// Forty hexadecimal digits that look like an info hash.
fn sample_hash(seed: u64) -> String {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..40)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            char::from_digit((state >> 32) as u32 % 16, 16).unwrap_or('0')
        })
        .collect()
}

pub fn file(path: &str, length: u64) -> FileEntry {
    FileEntry {
        path: path.to_owned(),
        length,
        padding: false,
    }
}

/// A torrent with one file named after it.
pub fn torrent(
    id: TorrentId,
    name: &str,
    status: TorrentStatus,
    total_bytes: u64,
    fraction: f64,
) -> TorrentSnapshot {
    let finished = fraction >= 1.0;
    let progress_bytes = (total_bytes as f64 * fraction) as u64;
    let running = matches!(status, TorrentStatus::Downloading | TorrentStatus::Seeding);
    TorrentSnapshot {
        id,
        info: Arc::new(TorrentInfo {
            info_hash: sample_hash(id as u64),
            name: name.to_owned(),
            magnet: format!("magnet:?xt=urn:btih:{:040x}", id),
            output_dir: "/home/ada/Downloads".into(),
            files: vec![file(name, total_bytes)],
        }),
        status,
        finished,
        error: None,
        total_bytes,
        progress_bytes,
        downloaded_bytes: progress_bytes,
        uploaded_bytes: if running { total_bytes / 9 } else { 0 },
        download_speed: 0,
        upload_speed: 0,
        eta: None,
        peers: PeerCounts::default(),
        file_progress: vec![progress_bytes],
        file_selected: vec![true],
    }
}

/// A list with one torrent in every state worth looking at.
pub fn sample_snapshot() -> Snapshot {
    let mut debian = torrent(
        6,
        "debian-13.8.0-amd64-netinst.iso",
        TorrentStatus::Downloading,
        794_820_608,
        0.42,
    );
    debian.download_speed = 11_800_000;
    debian.upload_speed = 384_000;
    debian.eta = Some(Duration::from_secs(39));
    debian.peers = PeerCounts {
        connected: 36,
        connecting: 4,
        seen: 1057,
    };

    let mut films = torrent(
        5,
        "Public Domain Film Collection",
        TorrentStatus::Downloading,
        18_420_000_000,
        0.071,
    );
    films.download_speed = 2_140_000;
    films.upload_speed = 96_000;
    films.eta = Some(Duration::from_secs(7990));
    films.peers = PeerCounts {
        connected: 9,
        connecting: 2,
        seen: 143,
    };
    let film_files = vec![
        file("Night of the Living Dead (1968).mkv", 4_810_000_000),
        file("His Girl Friday (1940).mkv", 3_920_000_000),
        file("The General (1926).mkv", 3_140_000_000),
        file("Nosferatu (1922).mkv", 2_760_000_000),
        file("Charade (1963).mkv", 3_780_000_000),
        file("README.txt", 10_000_000),
    ];
    films.file_progress = vec![1_307_820_000, 0, 0, 0, 0, 10_000_000];
    films.file_selected = vec![true, true, false, true, true, true];
    films.info = Arc::new(TorrentInfo {
        output_dir: "/home/ada/Downloads/Public Domain Film Collection".into(),
        files: film_files,
        ..(*films.info).clone()
    });

    let mut ubuntu = torrent(
        4,
        "ubuntu-26.04-desktop-amd64.iso",
        TorrentStatus::Seeding,
        6_114_000_000,
        1.0,
    );
    ubuntu.upload_speed = 1_260_000;
    ubuntu.peers = PeerCounts {
        connected: 14,
        connecting: 0,
        seen: 612,
    };

    let arch = torrent(
        3,
        "archlinux-2026.12.01-x86_64.iso",
        TorrentStatus::Paused,
        1_318_000_000,
        0.63,
    );
    let sintel = torrent(
        2,
        "Sintel (2010) 4K",
        TorrentStatus::Paused,
        5_210_000_000,
        1.0,
    );
    let fedora = torrent(
        1,
        "Fedora-Workstation-Live-43.iso",
        TorrentStatus::Checking,
        2_456_000_000,
        0.18,
    );

    Snapshot {
        state: EngineState::Running,
        torrents: vec![debian, films, ubuntu, arch, sintel, fedora],
        download_speed: 13_940_000,
        upload_speed: 1_740_000,
        listen_port: Some(42420),
        dht_nodes: Some(318),
        warning: None,
    }
}
