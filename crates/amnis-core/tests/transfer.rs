//! End-to-end checks of the engine against a real BitTorrent session.
//!
//! A second, independent session seeds a freshly created torrent on the
//! loopback interface, so the tests exercise the actual wire protocol without
//! touching the internet.

use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use amnis_core::{
    Backend, Command, Engine, EngineConfig, EngineState, Event, Preview, TorrentSource,
    TorrentStatus,
};
use librqbit::{CreateTorrentOptions, ListenerOptions, Session, SessionOptions};

const TIMEOUT: Duration = Duration::from_secs(60);

/// A session that serves a torrent built from files it owns.
struct Seeder {
    // Dropping the runtime stops the session.
    _runtime: tokio::runtime::Runtime,
    _session: Arc<Session>,
    address: SocketAddr,
    torrent_file: PathBuf,
}

impl Seeder {
    /// Seeds `content`, which may be a file or a folder under `root`.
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

fn config(root: &Path) -> EngineConfig {
    EngineConfig {
        download_dir: root.join("downloads"),
        session_dir: root.join("session"),
        dht_file: root.join("dht.json"),
        listen_port: Some(0),
        enable_utp: false,
        enable_upnp: false,
        enable_dht: false,
        enable_local_discovery: false,
        download_limit: None,
        upload_limit: None,
        seed_after_completion: true,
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

/// Polls until `done` holds, describing the engine if it never does.
fn wait_until(engine: &Engine, what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(
            started.elapsed() < TIMEOUT,
            "timed out waiting for {what}; engine: {}",
            describe(engine)
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn describe(engine: &Engine) -> String {
    let snapshot = engine.snapshot();
    let torrents: Vec<String> = snapshot
        .torrents
        .iter()
        .map(|torrent| {
            format!(
                "#{} {:?} finished={} {}/{} peers={:?} error={:?}",
                torrent.id,
                torrent.status,
                torrent.finished,
                torrent.progress_bytes,
                torrent.total_bytes,
                torrent.peers,
                torrent.error
            )
        })
        .collect();
    format!("{:?} {torrents:?}", snapshot.state)
}

fn wait_for_event<T>(engine: &Engine, what: &str, mut pick: impl FnMut(Event) -> Option<T>) -> T {
    let mut found = None;
    wait_until(engine, what, || {
        found = engine.poll_events().into_iter().find_map(&mut pick);
        found.is_some()
    });
    found.expect("event")
}

fn start(root: &Path) -> Engine {
    let engine = Engine::start(config(root), || {});
    wait_until(&engine, "the engine to start", || {
        engine.snapshot().state == EngineState::Running
    });
    engine
}

fn inspect(engine: &Engine, request: u64, torrent_file: &Path) -> Preview {
    engine.send(Command::Inspect {
        request,
        source: TorrentSource::File(torrent_file.to_path_buf()),
    });
    wait_for_event(engine, "the torrent to be inspected", |event| match event {
        Event::Inspected(preview) => Some(*preview),
        Event::InspectFailed { error, .. } => panic!("inspection failed: {error}"),
        _ => None,
    })
}

#[test]
fn downloads_a_single_file_and_keeps_it_across_restarts() {
    let root = tempfile::tempdir().expect("temp dir");
    let source = root.path().join("seed").join("payload.bin");
    let content = payload(700_000, 7);
    std::fs::create_dir_all(source.parent().expect("parent")).expect("seed dir");
    std::fs::write(&source, &content).expect("payload");
    let seeder = Seeder::serve(root.path(), &source);

    let engine = start(root.path());
    let preview = inspect(&engine, 1, &seeder.torrent_file);
    assert_eq!(preview.request, 1);
    assert_eq!(preview.name, "payload.bin");
    assert_eq!(preview.total_bytes, content.len() as u64);
    assert_eq!(preview.files.len(), 1);
    assert_eq!(preview.files[0].path, "payload.bin");
    assert_eq!(preview.subfolder, None);
    assert!(!preview.already_added);

    let downloads = root.path().join("downloads");
    let mut request = preview.into_request(&downloads, None, false);
    request.peers.push(seeder.address);
    engine.send(Command::Add(request));

    let id = wait_for_event(&engine, "the download to complete", |event| match event {
        Event::Completed { id, .. } => Some(id),
        Event::Error { action, message } => panic!("could not {action}: {message}"),
        _ => None,
    });
    assert_eq!(
        std::fs::read(downloads.join("payload.bin")).expect("downloaded file"),
        content
    );

    let snapshot = engine.snapshot();
    let torrent = snapshot.torrent(id).expect("torrent in snapshot");
    assert_eq!(torrent.status, TorrentStatus::Seeding);
    assert!(torrent.finished);
    assert_eq!(torrent.progress_bytes, content.len() as u64);
    assert_eq!(torrent.info.primary_path(), downloads.join("payload.bin"));
    assert!(torrent.info.magnet.starts_with("magnet:?xt=urn:btih:"));

    // The same torrent is recognised instead of being added twice.
    let again = inspect(&engine, 2, &seeder.torrent_file);
    assert!(again.already_added);

    engine.send(Command::Pause(id));
    wait_until(&engine, "the torrent to pause", || {
        engine
            .snapshot()
            .torrent(id)
            .is_some_and(|torrent| torrent.status == TorrentStatus::Paused && torrent.finished)
    });

    // A new engine over the same folders restores the torrent as it was.
    engine.shutdown();
    drop(engine);
    let engine = start(root.path());
    wait_until(&engine, "the torrent to be restored", || {
        engine
            .snapshot()
            .torrents
            .iter()
            .any(|torrent| torrent.status == TorrentStatus::Paused && torrent.finished)
    });
    assert!(
        engine.poll_events().is_empty(),
        "a restored torrent must not be reported as newly completed"
    );
    let id = engine.snapshot().torrents[0].id;

    engine.send(Command::Remove {
        id,
        delete_files: true,
    });
    wait_until(&engine, "the torrent to be removed", || {
        engine.snapshot().torrents.is_empty()
    });
    wait_until(&engine, "the downloaded file to be deleted", || {
        !downloads.join("payload.bin").exists()
    });
}

#[test]
fn downloads_only_the_selected_files_into_a_subfolder() {
    let root = tempfile::tempdir().expect("temp dir");
    let album = root.path().join("seed").join("album");
    std::fs::create_dir_all(&album).expect("seed dir");
    let wanted = payload(300_000, 11);
    std::fs::write(album.join("wanted.bin"), &wanted).expect("wanted");
    std::fs::write(album.join("skipped.bin"), payload(300_000, 13)).expect("skipped");
    let seeder = Seeder::serve(root.path(), &album);

    let engine = start(root.path());
    let preview = inspect(&engine, 1, &seeder.torrent_file);
    assert_eq!(preview.name, "album");
    assert_eq!(preview.subfolder, Some(PathBuf::from("album")));
    assert_eq!(preview.total_bytes, 600_000);
    let wanted_index = preview
        .files
        .iter()
        .position(|file| file.path == "wanted.bin")
        .expect("wanted file listed");

    let downloads = root.path().join("elsewhere");
    assert_eq!(preview.output_dir(&downloads), downloads.join("album"));
    let mut request = preview.into_request(&downloads, Some(vec![wanted_index]), false);
    request.peers.push(seeder.address);
    engine.send(Command::Add(request));

    let id = wait_for_event(&engine, "the download to complete", |event| match event {
        Event::Completed { id, .. } => Some(id),
        Event::Error { action, message } => panic!("could not {action}: {message}"),
        _ => None,
    });
    assert_eq!(
        std::fs::read(downloads.join("album").join("wanted.bin")).expect("wanted file"),
        wanted
    );

    let snapshot = engine.snapshot();
    let torrent = snapshot.torrent(id).expect("torrent in snapshot");
    // Selections are accounted in whole pieces, so the total may include the
    // start of a neighbouring file but never the whole torrent.
    assert!(
        (300_000..600_000).contains(&torrent.total_bytes),
        "only the selection counts, got {}",
        torrent.total_bytes
    );
    assert_eq!(torrent.progress_bytes, torrent.total_bytes);
    assert_eq!(torrent.info.primary_path(), downloads.join("album"));
    let selected: Vec<bool> = torrent.file_selected.clone();
    assert_eq!(selected.iter().filter(|selected| **selected).count(), 1);
    assert!(selected[wanted_index]);
}

#[test]
fn reports_sources_that_cannot_be_read() {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = start(root.path());

    let bogus = root.path().join("bogus.torrent");
    std::fs::write(&bogus, b"this is not a torrent").expect("bogus file");
    engine.send(Command::Inspect {
        request: 9,
        source: TorrentSource::File(bogus),
    });
    let (request, error) =
        wait_for_event(&engine, "the failure to be reported", |event| match event {
            Event::InspectFailed { request, error } => Some((request, error)),
            _ => None,
        });
    assert_eq!(request, 9);
    assert!(!error.is_empty());

    engine.send(Command::Pause(12345));
    let action = wait_for_event(
        &engine,
        "the missing torrent to be reported",
        |event| match event {
            Event::Error { action, .. } => Some(action),
            _ => None,
        },
    );
    assert_eq!(action, "pause the torrent");
}
