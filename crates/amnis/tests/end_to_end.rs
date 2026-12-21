//! Runs the real interface on top of the real engine.
//!
//! A second BitTorrent session seeds a file on the loopback interface. The
//! test then does what a person would do: open the torrent, confirm the
//! download, wait for it and remove it again. Nothing leaves the machine.

mod support;

use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use amnis::App;
use amnis_core::{
    Backend, Command, Engine, EngineConfig, Event, Settings, Snapshot, TorrentSource,
};
use eframe::egui::{Key, Role};
use egui_kittest::{Harness, kittest::Queryable as _};
use librqbit::{CreateTorrentOptions, ListenerOptions, Session, SessionOptions};
use support::{WINDOW_SIZE, Window, harness_for};

const TIMEOUT: Duration = Duration::from_secs(60);

/// A session that serves a torrent built from a file it owns.
struct Seeder {
    // Dropping the runtime stops the session.
    _runtime: tokio::runtime::Runtime,
    _session: Arc<Session>,
    address: SocketAddr,
    torrent_file: PathBuf,
}

impl Seeder {
    fn serve(root: &Path, content: &Path) -> Self {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let (session, torrent) = runtime.block_on(async {
            let session = Session::new_with_opts(
                root.join("seeder-default"),
                SessionOptions {
                    dht: None,
                    disable_local_service_discovery: true,
                    listen: Some(ListenerOptions {
                        listen_addr: (Ipv6Addr::UNSPECIFIED, 0).into(),
                        ..ListenerOptions::default()
                    }),
                    ..SessionOptions::default()
                },
            )
            .await
            .expect("seeder session");
            let options = CreateTorrentOptions {
                name: None,
                trackers: Vec::new(),
                piece_length: Some(32 * 1024),
            };
            let (torrent, _handle) = session
                .create_and_serve_torrent(content, options)
                .await
                .expect("seeded torrent");
            (session, torrent.as_bytes().expect("torrent bytes"))
        });

        let torrent_file = root.join("content.torrent");
        std::fs::write(&torrent_file, &torrent).expect("torrent file");
        let port = session.listen_addr().expect("seeder port").port();
        Self {
            _runtime: runtime,
            _session: session,
            address: (Ipv4Addr::LOCALHOST, port).into(),
            torrent_file,
        }
    }
}

/// The real engine, told where the seeder is.
///
/// The torrent has no tracker and discovery is switched off, so nothing
/// would otherwise lead the engine to the only peer that has the data.
struct Introduced {
    engine: Engine,
    seeder: SocketAddr,
}

impl Backend for Introduced {
    fn snapshot(&self) -> Arc<Snapshot> {
        self.engine.snapshot()
    }

    fn send(&self, mut command: Command) {
        if let Command::Add(request) = &mut command {
            request.peers.push(self.seeder);
        }
        self.engine.send(command);
    }

    fn poll_events(&self) -> Vec<Event> {
        self.engine.poll_events()
    }
}

/// Deterministic bytes that do not compress into a single repeated piece.
fn payload(length: usize, seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
}

/// Draws frames until `done` holds, as a window does while it waits.
fn frames_until(
    window: &mut Harness<'_, Window>,
    backend: &Introduced,
    what: &str,
    mut done: impl FnMut(&Harness<'_, Window>) -> bool,
) {
    let started = Instant::now();
    loop {
        window.step();
        if done(window) {
            return;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "timed out waiting for {what}; engine: {:?}",
            backend.snapshot()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_torrent_file_is_downloaded_and_removed_through_the_interface() {
    let root = tempfile::tempdir().expect("temporary folder");
    let source = root.path().join("seed").join("holiday.bin");
    let content = payload(600_000, 11);
    std::fs::create_dir_all(source.parent().expect("parent")).expect("seed folder");
    std::fs::write(&source, &content).expect("payload");
    let seeder = Seeder::serve(root.path(), &source);

    let downloads = root.path().join("downloads");
    let engine = Engine::start(
        EngineConfig {
            download_dir: downloads.clone(),
            session_dir: root.path().join("session"),
            dht_file: root.path().join("dht.json"),
            listen_port: Some(0),
            enable_utp: false,
            enable_upnp: false,
            enable_dht: false,
            enable_local_discovery: false,
            download_limit: None,
            upload_limit: None,
            seed_after_completion: true,
        },
        || {},
    );
    let backend = Arc::new(Introduced {
        engine,
        seeder: seeder.address,
    });
    let settings = Settings {
        download_dir: downloads.clone(),
        ..Settings::default()
    };
    let mut window = harness_for(App::new(backend.clone(), settings, None), WINDOW_SIZE);

    // Opening the file shows what it contains before anything is downloaded.
    window
        .state_mut()
        .0
        .open_source(TorrentSource::File(seeder.torrent_file.clone()));
    frames_until(&mut window, &backend, "the torrent details", |window| {
        window.query_by_label("Download").is_some()
    });
    assert!(!downloads.join("holiday.bin").exists());

    window.get_by_label("Download").click();
    frames_until(&mut window, &backend, "the download to finish", |window| {
        window
            .query_by_label("holiday.bin finished downloading")
            .is_some()
    });
    assert_eq!(
        std::fs::read(downloads.join("holiday.bin")).expect("downloaded file"),
        content
    );
    let snapshot = backend.snapshot();
    assert_eq!(snapshot.torrents.len(), 1);
    assert!(snapshot.torrents[0].finished);

    // Removing it together with its files leaves nothing behind.
    window
        .get_by_role_and_label(Role::ListItem, "holiday.bin")
        .click();
    window.step();
    window.key_press(Key::Delete);
    frames_until(&mut window, &backend, "the confirmation", |window| {
        window.query_by_label("Remove torrent?").is_some()
    });
    window
        .get_by_label("Also delete the downloaded files")
        .click();
    window.step();
    window.get_by_label("Remove").click();
    frames_until(
        &mut window,
        &backend,
        "the torrent to be removed",
        |window| window.query_by_label("No torrents yet").is_some(),
    );
    assert!(!downloads.join("holiday.bin").exists());

    backend.engine.shutdown();
}
