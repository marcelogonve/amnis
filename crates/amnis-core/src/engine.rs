//! The BitTorrent engine and the interface front ends use to drive it.
//!
//! The session runs on a dedicated thread with its own async runtime, so a
//! front end never blocks on the network or the disk. Communication is
//! one-way in each direction: [`Command`]s are queued for the engine, and the
//! engine publishes a fresh [`Snapshot`] about once a second plus [`Event`]s
//! for things that happen at a specific moment.

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    net::Ipv6Addr,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, RwLock, mpsc as std_mpsc},
    thread,
    time::Duration,
};

use anyhow::{Context as _, bail};
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListOnlyResponse,
    ListenerMode, ListenerOptions, ManagedTorrent, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStatsState, api::TorrentIdOrHash, dht::DhtPersistenceConfig,
    generate_azereus_style, limits::LimitsConfig,
};
use tokio::{
    sync::{Notify, mpsc},
    task::AbortHandle,
};
use tracing::{debug, error, info, warn};

use crate::{
    model::{
        AddRequest, EngineState, FileEntry, PeerCounts, Preview, Snapshot, TorrentId, TorrentInfo,
        TorrentSnapshot, TorrentStatus,
    },
    paths::Paths,
    settings::Settings,
    source::{TorrentSource, magnet_link},
};

/// How often a new snapshot is published while nothing else happens.
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// How long a shutdown may take before the caller stops waiting for it.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// How the engine is set up when it starts.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Default destination, used to derive where a preview would be saved.
    pub download_dir: PathBuf,
    /// Folder holding the list of torrents and their resume data.
    pub session_dir: PathBuf,
    /// File holding the DHT routing table between runs.
    pub dht_file: PathBuf,
    /// Port for incoming connections. `Some(0)` picks a free one and `None`
    /// disables listening altogether.
    pub listen_port: Option<u16>,
    pub enable_utp: bool,
    pub enable_upnp: bool,
    pub enable_dht: bool,
    pub enable_local_discovery: bool,
    /// Bytes per second; `None` is unlimited.
    pub download_limit: Option<u32>,
    /// Bytes per second; `None` is unlimited.
    pub upload_limit: Option<u32>,
    pub seed_after_completion: bool,
}

impl EngineConfig {
    pub fn from_settings(settings: &Settings, paths: &Paths) -> Self {
        Self {
            download_dir: settings.download_dir.clone(),
            session_dir: paths.session_dir(),
            dht_file: paths.dht_file(),
            listen_port: Some(settings.listen_port),
            enable_utp: settings.enable_utp,
            enable_upnp: settings.enable_upnp,
            enable_dht: settings.enable_dht,
            enable_local_discovery: settings.enable_local_discovery,
            download_limit: settings.download_limit_bps(),
            upload_limit: settings.upload_limit_bps(),
            seed_after_completion: settings.seed_after_completion,
        }
    }
}

/// A request for the engine to do something.
///
/// Commands never fail synchronously. Problems are reported later through
/// [`Event::Error`] or a more specific event.
#[derive(Debug, Clone)]
pub enum Command {
    /// Resolve what a source contains without downloading it. Answered with
    /// [`Event::Inspected`] or [`Event::InspectFailed`] carrying `request`.
    Inspect {
        request: u64,
        source: TorrentSource,
    },
    /// Give up on a pending [`Command::Inspect`].
    CancelInspect {
        request: u64,
    },
    /// Add a torrent, usually built from a [`Preview`].
    Add(AddRequest),
    Pause(TorrentId),
    Resume(TorrentId),
    PauseAll,
    ResumeAll,
    /// Forget a torrent, optionally deleting what it downloaded.
    Remove {
        id: TorrentId,
        delete_files: bool,
    },
    /// Choose which files of a torrent are downloaded.
    SetFiles {
        id: TorrentId,
        files: Vec<usize>,
    },
    /// Change the global rate limits, in bytes per second.
    SetLimits {
        download: Option<u32>,
        upload: Option<u32>,
    },
    /// Choose whether torrents keep running once they complete.
    SetSeedAfterCompletion(bool),
}

/// Something that happened inside the engine at a specific moment.
#[derive(Debug, Clone)]
pub enum Event {
    Inspected(Box<Preview>),
    InspectFailed {
        request: u64,
        error: String,
    },
    Added {
        id: TorrentId,
        name: String,
    },
    /// The torrent was already part of the session, so nothing changed.
    AlreadyAdded {
        name: String,
    },
    /// A torrent finished downloading during this run.
    Completed {
        id: TorrentId,
        name: String,
    },
    /// A command could not be carried out.
    Error {
        /// What was being attempted, phrased to follow "Could not".
        action: String,
        message: String,
    },
}

/// The surface a front end needs in order to drive an engine.
///
/// [`Engine`] is the real implementation. Tests and previews can substitute
/// their own.
pub trait Backend: Send + Sync {
    /// The most recently published state.
    fn snapshot(&self) -> Arc<Snapshot>;
    /// Queues a command.
    fn send(&self, command: Command);
    /// Takes every event that arrived since the last call.
    fn poll_events(&self) -> Vec<Event>;
}

/// A running BitTorrent session.
///
/// Dropping the engine shuts the session down.
pub struct Engine {
    messages: mpsc::UnboundedSender<Message>,
    shared: Arc<Shared>,
    events: Mutex<std_mpsc::Receiver<Event>>,
    thread: Mutex<Option<thread::JoinHandle<()>>>,
}

enum Message {
    Command(Command),
    Shutdown(std_mpsc::Sender<()>),
}

struct Shared {
    snapshot: RwLock<Arc<Snapshot>>,
    /// Tells the front end that there is something new to look at.
    waker: Box<dyn Fn() + Send + Sync>,
}

impl Engine {
    /// Starts the engine on its own thread and returns immediately.
    ///
    /// `waker` is called from the engine thread whenever a new snapshot or
    /// event is available. It should be cheap, for example a request to
    /// repaint.
    pub fn start(config: EngineConfig, waker: impl Fn() + Send + Sync + 'static) -> Self {
        let (messages, inbox) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = std_mpsc::channel();
        let shared = Arc::new(Shared {
            snapshot: RwLock::new(Arc::new(Snapshot::default())),
            waker: Box::new(waker),
        });
        let publisher = Publisher {
            shared: shared.clone(),
            events: event_tx,
        };

        let spawned = thread::Builder::new()
            .name("amnis-engine".to_owned())
            .spawn({
                let publisher = publisher.clone();
                move || match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .thread_name("amnis-worker")
                    .build()
                {
                    Ok(runtime) => runtime.block_on(run(config, inbox, publisher)),
                    Err(error) => publisher.fail(format!("could not start the runtime: {error}")),
                }
            });
        let thread = match spawned {
            Ok(handle) => Some(handle),
            Err(error) => {
                publisher.fail(format!("could not start the engine thread: {error}"));
                None
            }
        };

        Self {
            messages,
            shared,
            events: Mutex::new(event_rx),
            thread: Mutex::new(thread),
        }
    }

    /// Stops the session, flushing resume data, and waits for it to finish.
    ///
    /// Safe to call more than once.
    pub fn shutdown(&self) {
        let handle = self
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let Some(handle) = handle else { return };

        let (ack_tx, ack_rx) = std_mpsc::channel();
        if self.messages.send(Message::Shutdown(ack_tx)).is_ok() {
            match ack_rx.recv_timeout(SHUTDOWN_TIMEOUT) {
                Ok(()) => {
                    if handle.join().is_err() {
                        error!("the engine thread panicked while shutting down");
                    }
                }
                // The thread is left to finish on its own rather than
                // keeping the application from closing.
                Err(_) => warn!("the engine did not shut down in time"),
            }
        }
    }
}

impl Backend for Engine {
    fn snapshot(&self) -> Arc<Snapshot> {
        self.shared
            .snapshot
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn send(&self, command: Command) {
        if self.messages.send(Message::Command(command)).is_err() {
            warn!("the engine is no longer running, command dropped");
        }
    }

    fn poll_events(&self) -> Vec<Event> {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .try_iter()
            .collect()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Hands snapshots and events to the front end.
#[derive(Clone)]
struct Publisher {
    shared: Arc<Shared>,
    events: std_mpsc::Sender<Event>,
}

impl Publisher {
    fn publish(&self, snapshot: Snapshot) {
        *self
            .shared
            .snapshot
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Arc::new(snapshot);
        (self.shared.waker)();
    }

    fn emit(&self, event: Event) {
        // Sending only fails once the engine handle is gone, and then nobody
        // is left to care about the event.
        if self.events.send(event).is_ok() {
            (self.shared.waker)();
        }
    }

    fn fail(&self, message: String) {
        error!(%message, "the engine cannot run");
        self.publish(Snapshot {
            state: EngineState::Failed(message),
            ..Snapshot::default()
        });
    }
}

async fn run(
    config: EngineConfig,
    mut inbox: mpsc::UnboundedReceiver<Message>,
    publisher: Publisher,
) {
    let (session, warning) = match create_session(&config).await {
        Ok(created) => created,
        Err(error) => {
            publisher.fail(format!("{error:#}"));
            // Stay around so that a shutdown request is still acknowledged.
            while let Some(message) = inbox.recv().await {
                if let Message::Shutdown(ack) = message {
                    let _ = ack.send(());
                    break;
                }
            }
            return;
        }
    };
    info!(port = ?session.listen_addr().map(|addr| addr.port()), "session started");

    let mut worker = Worker {
        session,
        publisher,
        refresh: Arc::new(Notify::new()),
        default_dir: config.download_dir,
        seed_after_completion: config.seed_after_completion,
        warning,
        inspections: HashMap::new(),
        infos: HashMap::new(),
        finished: HashMap::new(),
    };
    let mut ticker = tokio::time::interval(REFRESH_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            _ = worker.refresh.notified() => {}
            message = inbox.recv() => match message {
                Some(Message::Command(command)) => worker.handle(command),
                Some(Message::Shutdown(ack)) => {
                    worker.session.stop().await;
                    let _ = ack.send(());
                    break;
                }
                None => {
                    worker.session.stop().await;
                    break;
                }
            },
        }
        worker.refresh_snapshot();
    }
    info!("session stopped");
}

/// Creates the session, falling back to a free port if the configured one
/// cannot be used.
async fn create_session(config: &EngineConfig) -> anyhow::Result<(Arc<Session>, Option<String>)> {
    let first = Session::new_with_opts(
        config.download_dir.clone(),
        session_options(config, config.listen_port),
    )
    .await;
    let error = match first {
        Ok(session) => return Ok((session, None)),
        Err(error) => error,
    };
    let Some(port) = config.listen_port.filter(|port| *port != 0) else {
        return Err(error.context("could not start the BitTorrent session"));
    };

    warn!(port, error = %format!("{error:#}"), "retrying on a free port");
    let session = Session::new_with_opts(
        config.download_dir.clone(),
        session_options(config, Some(0)),
    )
    .await
    .context("could not start the BitTorrent session")?;
    let warning = match session.listen_addr() {
        Some(addr) => format!(
            "Port {port} is not available, so port {} is used for now.",
            addr.port()
        ),
        None => format!("Port {port} is not available."),
    };
    Ok((session, Some(warning)))
}

fn session_options(config: &EngineConfig, listen_port: Option<u16>) -> SessionOptions {
    let listen = listen_port.map(|port| ListenerOptions {
        mode: if config.enable_utp {
            ListenerMode::TcpAndUtp
        } else {
            ListenerMode::TcpOnly
        },
        listen_addr: (Ipv6Addr::UNSPECIFIED, port).into(),
        enable_upnp_port_forwarding: config.enable_upnp,
        ..ListenerOptions::default()
    });
    let dht = config.enable_dht.then(|| DhtSessionConfig {
        bootstrap_addrs: None,
        port: None,
        persistence: Some(DhtPersistenceConfig {
            dump_interval: None,
            config_filename: Some(config.dht_file.clone()),
        }),
    });

    SessionOptions {
        dht,
        fastresume: true,
        persistence: Some(SessionPersistenceConfig::Json {
            folder: Some(config.session_dir.clone()),
        }),
        peer_id: Some(generate_azereus_style(*b"AM", version_digits())),
        listen,
        ratelimits: LimitsConfig {
            download_bps: config.download_limit.and_then(NonZeroU32::new),
            upload_bps: config.upload_limit.and_then(NonZeroU32::new),
        },
        disable_local_service_discovery: !config.enable_local_discovery,
        client_name_and_version: Some(format!("Amnis {}", env!("CARGO_PKG_VERSION"))),
        ..SessionOptions::default()
    }
}

/// The crate version as the four digits a peer id carries.
fn version_digits() -> (u8, u8, u8, u8) {
    let digit = |text: &str| text.parse::<u8>().map_or(0, |value| value.min(9));
    (
        digit(env!("CARGO_PKG_VERSION_MAJOR")),
        digit(env!("CARGO_PKG_VERSION_MINOR")),
        digit(env!("CARGO_PKG_VERSION_PATCH")),
        0,
    )
}

/// State owned by the engine loop.
struct Worker {
    session: Arc<Session>,
    publisher: Publisher,
    /// Asks the loop for a snapshot ahead of the next tick.
    refresh: Arc<Notify>,
    default_dir: PathBuf,
    seed_after_completion: bool,
    warning: Option<String>,
    /// Pending inspections by request, so they can be cancelled.
    inspections: HashMap<u64, AbortHandle>,
    /// Immutable torrent details, built once per torrent.
    infos: HashMap<TorrentId, Arc<TorrentInfo>>,
    /// Whether each torrent was complete the last time it was looked at.
    finished: HashMap<TorrentId, bool>,
}

impl Worker {
    fn handle(&mut self, command: Command) {
        debug!(?command, "handling command");
        match command {
            Command::Inspect { request, source } => self.inspect(request, source),
            Command::CancelInspect { request } => {
                if let Some(task) = self.inspections.remove(&request) {
                    task.abort();
                }
            }
            Command::Add(request) => self.add(request),
            Command::Pause(id) => self.act("pause the torrent", move |session| async move {
                let handle = torrent(&session, id)?;
                session.pause(&handle).await
            }),
            Command::Resume(id) => self.act("resume the torrent", move |session| async move {
                let handle = torrent(&session, id)?;
                session.unpause(&handle).await
            }),
            Command::PauseAll => self.act("pause all torrents", |session| async move {
                for handle in handles(&session) {
                    if !handle.is_paused() {
                        // One torrent failing to pause must not stop the rest.
                        if let Err(error) = session.pause(&handle).await {
                            debug!(id = handle.id(), error = %format!("{error:#}"), "not paused");
                        }
                    }
                }
                Ok(())
            }),
            Command::ResumeAll => self.act("resume all torrents", |session| async move {
                for handle in handles(&session) {
                    if handle.is_paused()
                        && let Err(error) = session.unpause(&handle).await
                    {
                        debug!(id = handle.id(), error = %format!("{error:#}"), "not resumed");
                    }
                }
                Ok(())
            }),
            Command::Remove { id, delete_files } => {
                self.act("remove the torrent", move |session| async move {
                    session.delete(TorrentIdOrHash::Id(id), delete_files).await
                });
            }
            Command::SetFiles { id, files } => {
                self.act("change the selected files", move |session| async move {
                    let handle = torrent(&session, id)?;
                    let files: HashSet<usize> = files.into_iter().collect();
                    session.update_only_files(&handle, &files).await
                });
            }
            Command::SetLimits { download, upload } => {
                let limits = &self.session.ratelimits;
                limits.set_download_bps(download.and_then(NonZeroU32::new));
                limits.set_upload_bps(upload.and_then(NonZeroU32::new));
            }
            Command::SetSeedAfterCompletion(seed) => self.seed_after_completion = seed,
        }
    }

    /// Runs an action in the background and reports its failure, if any.
    fn act<F, Fut>(&self, action: &'static str, run: F)
    where
        F: FnOnce(Arc<Session>) -> Fut + Send + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send,
    {
        let session = self.session.clone();
        let publisher = self.publisher.clone();
        let refresh = self.refresh.clone();
        tokio::spawn(async move {
            if let Err(error) = run(session).await {
                warn!(action, error = %format!("{error:#}"), "command failed");
                publisher.emit(Event::Error {
                    action: action.to_owned(),
                    message: format!("{error:#}"),
                });
            }
            refresh.notify_one();
        });
    }

    fn inspect(&mut self, request: u64, source: TorrentSource) {
        let session = self.session.clone();
        let publisher = self.publisher.clone();
        let default_dir = self.default_dir.clone();
        let task = tokio::spawn(async move {
            let event = match inspect(&session, &default_dir, request, source).await {
                Ok(preview) => Event::Inspected(Box::new(preview)),
                Err(error) => Event::InspectFailed {
                    request,
                    error: format!("{error:#}"),
                },
            };
            publisher.emit(event);
        });
        self.inspections.retain(|_, task| !task.is_finished());
        self.inspections.insert(request, task.abort_handle());
    }

    fn add(&self, request: AddRequest) {
        let session = self.session.clone();
        let publisher = self.publisher.clone();
        let refresh = self.refresh.clone();
        tokio::spawn(async move {
            let event = match add(&session, request).await {
                Ok(event) => event,
                Err(error) => Event::Error {
                    action: "add the torrent".to_owned(),
                    message: format!("{error:#}"),
                },
            };
            publisher.emit(event);
            refresh.notify_one();
        });
    }

    fn refresh_snapshot(&mut self) {
        let handles = handles(&self.session);
        let alive: HashSet<TorrentId> = handles.iter().map(|handle| handle.id()).collect();
        self.infos.retain(|id, _| alive.contains(id));
        self.finished.retain(|id, _| alive.contains(id));

        let mut torrents = Vec::with_capacity(handles.len());
        for handle in &handles {
            let id = handle.id();
            let info = self
                .infos
                .entry(id)
                .or_insert_with(|| Arc::new(torrent_info(handle)))
                .clone();
            let torrent = torrent_snapshot(handle, info);
            self.track_completion(handle, &torrent);
            torrents.push(torrent);
        }
        // Newest first.
        torrents.sort_by_key(|torrent| std::cmp::Reverse(torrent.id));

        let stats = self.session.stats_snapshot();
        self.publisher.publish(Snapshot {
            state: EngineState::Running,
            torrents,
            download_speed: stats.download_speed.as_bytes(),
            upload_speed: stats.upload_speed.as_bytes(),
            listen_port: self.session.listen_addr().map(|addr| addr.port()),
            dht_nodes: self
                .session
                .get_dht()
                .map(|dht| dht.stats())
                .map(|stats| stats.routing_table_size + stats.routing_table_size_v6),
            warning: self.warning.clone(),
        });
    }

    /// Notices the moment a torrent goes from incomplete to complete.
    fn track_completion(&mut self, handle: &Arc<ManagedTorrent>, torrent: &TorrentSnapshot) {
        // Completion is unknown while data on disk is still being verified,
        // so a torrent that was already complete does not count as new.
        if torrent.status == TorrentStatus::Checking || torrent.status == TorrentStatus::Error {
            self.finished.remove(&torrent.id);
            return;
        }
        let just_completed = match self.finished.insert(torrent.id, torrent.finished) {
            Some(was_finished) => torrent.finished && !was_finished,
            // A download can complete before it is ever seen in progress.
            // Having received data since it started tells it apart from a
            // torrent that was simply complete on disk.
            None => torrent.finished && torrent.downloaded_bytes > 0,
        };
        if !just_completed {
            return;
        }

        info!(id = torrent.id, name = %torrent.info.name, "download completed");
        self.publisher.emit(Event::Completed {
            id: torrent.id,
            name: torrent.info.name.clone(),
        });
        if !self.seed_after_completion {
            let handle = handle.clone();
            self.act("pause the completed torrent", move |session| async move {
                session.pause(&handle).await
            });
        }
    }
}

fn handles(session: &Session) -> Vec<Arc<ManagedTorrent>> {
    session.with_torrents(|torrents| torrents.map(|(_, handle)| handle.clone()).collect())
}

fn torrent(session: &Session, id: TorrentId) -> anyhow::Result<Arc<ManagedTorrent>> {
    session
        .get(TorrentIdOrHash::Id(id))
        .context("the torrent no longer exists")
}

async fn inspect(
    session: &Arc<Session>,
    default_dir: &Path,
    request: u64,
    source: TorrentSource,
) -> anyhow::Result<Preview> {
    let fallback_name = source.label();
    let add = match &source {
        TorrentSource::Magnet(link) | TorrentSource::Url(link) => {
            AddTorrent::from_url(link.as_str())
        }
        TorrentSource::File(path) => AddTorrent::from_bytes(
            tokio::fs::read(path)
                .await
                .with_context(|| format!("could not read {}", path.display()))?,
        ),
    };
    let options = AddTorrentOptions {
        list_only: true,
        ..AddTorrentOptions::default()
    };
    let AddTorrentResponse::ListOnly(listing) = session.add_torrent(add, Some(options)).await?
    else {
        bail!("the session did not return the contents of the torrent");
    };
    Ok(preview(
        session,
        default_dir,
        request,
        fallback_name,
        listing,
    ))
}

fn preview(
    session: &Session,
    default_dir: &Path,
    request: u64,
    fallback_name: String,
    listing: ListOnlyResponse,
) -> Preview {
    let files: Vec<FileEntry> = listing
        .info
        .iter_file_details()
        .map(|file| FileEntry {
            path: display_path(&file.filename.to_pathbuf()),
            length: file.len,
            padding: file.attrs().padding,
        })
        .collect();
    let subfolder = listing
        .output_folder
        .strip_prefix(default_dir)
        .ok()
        .filter(|relative| !relative.as_os_str().is_empty())
        .map(Path::to_path_buf);
    let name = listing
        .info
        .name()
        .filter(|name| !name.is_empty())
        .map(|name| name.into_owned())
        .unwrap_or(fallback_name);

    Preview {
        request,
        name,
        info_hash: listing.info_hash.as_string(),
        total_bytes: listing.info.lengths().total_length(),
        files,
        subfolder,
        preselected: listing.only_files,
        already_added: session
            .get(TorrentIdOrHash::Hash(listing.info_hash))
            .is_some(),
        torrent: listing.torrent_bytes,
        peers: listing.seen_peers,
    }
}

async fn add(session: &Arc<Session>, request: AddRequest) -> anyhow::Result<Event> {
    let output_folder = request
        .output_dir
        .to_str()
        .context("the destination folder is not valid Unicode")?
        .to_owned();
    let options = AddTorrentOptions {
        paused: request.paused,
        only_files: request.only_files,
        // Without this, data already on disk would be refused instead of
        // verified and resumed.
        overwrite: true,
        output_folder: Some(output_folder),
        initial_peers: (!request.peers.is_empty()).then_some(request.peers),
        ..AddTorrentOptions::default()
    };
    let response = session
        .add_torrent(AddTorrent::from_bytes(request.torrent), Some(options))
        .await?;
    match response {
        AddTorrentResponse::Added(id, handle) => Ok(Event::Added {
            id,
            name: display_name(&handle),
        }),
        AddTorrentResponse::AlreadyManaged(_, handle) => Ok(Event::AlreadyAdded {
            name: display_name(&handle),
        }),
        AddTorrentResponse::ListOnly(_) => {
            bail!("the session listed the torrent instead of adding it")
        }
    }
}

fn display_name(handle: &ManagedTorrent) -> String {
    handle
        .name()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| handle.info_hash().as_string())
}

/// A relative path with `/` separators on every platform.
fn display_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn torrent_info(handle: &ManagedTorrent) -> TorrentInfo {
    let info_hash = handle.info_hash().as_string();
    let name = display_name(handle);
    let files = handle
        .with_metadata(|metadata| {
            metadata
                .file_infos
                .iter()
                .map(|file| FileEntry {
                    path: display_path(&file.relative_filename),
                    length: file.len,
                    padding: file.attrs.padding,
                })
                .collect()
        })
        .unwrap_or_default();
    let mut trackers: Vec<String> = handle
        .shared()
        .trackers
        .iter()
        .map(|tracker| tracker.to_string())
        .collect();
    trackers.sort();

    TorrentInfo {
        magnet: magnet_link(&info_hash, &name, &trackers),
        info_hash,
        name,
        output_dir: handle.output_folder().to_path_buf(),
        files,
    }
}

fn torrent_snapshot(handle: &ManagedTorrent, info: Arc<TorrentInfo>) -> TorrentSnapshot {
    let stats = handle.stats();
    let (status, finished) = match stats.state {
        TorrentStatsState::Initializing { .. } => (TorrentStatus::Checking, false),
        TorrentStatsState::Paused => (TorrentStatus::Paused, stats.finished),
        TorrentStatsState::Live if stats.finished => (TorrentStatus::Seeding, true),
        TorrentStatsState::Live => (TorrentStatus::Downloading, false),
        TorrentStatsState::Error => (TorrentStatus::Error, false),
    };

    let (download_speed, upload_speed, downloaded_bytes, peers) = match &stats.live {
        Some(live) => {
            let counts = &live.snapshot.peer_stats;
            (
                live.download_speed.as_bytes(),
                live.upload_speed.as_bytes(),
                live.snapshot.downloaded_and_checked_bytes,
                PeerCounts {
                    connected: counts.live,
                    connecting: counts.connecting,
                    seen: counts.seen,
                },
            )
        }
        None => (0, 0, 0, PeerCounts::default()),
    };
    let remaining = stats.total_bytes.saturating_sub(stats.progress_bytes);
    let eta = (status == TorrentStatus::Downloading && download_speed > 0 && remaining > 0)
        .then(|| Duration::from_secs(remaining.div_ceil(download_speed)));

    let file_selected = match handle.only_files() {
        Some(selected) => {
            let mut flags = vec![false; info.files.len()];
            for index in selected {
                if let Some(flag) = flags.get_mut(index) {
                    *flag = true;
                }
            }
            flags
        }
        None => vec![true; info.files.len()],
    };

    TorrentSnapshot {
        id: handle.id(),
        info,
        status,
        finished,
        error: stats.error,
        total_bytes: stats.total_bytes,
        progress_bytes: stats.progress_bytes,
        downloaded_bytes,
        uploaded_bytes: stats.uploaded_bytes,
        download_speed,
        upload_speed,
        eta,
        peers,
        file_progress: stats.file_progress,
        file_selected,
    }
}
