//! Keeping to one running Amnis for each profile.
//!
//! A session cannot share its folder with another one, and the system starts
//! the program again each time a torrent file or a magnet link is opened. So
//! the first Amnis to start claims the profile, and one that is started later
//! hands over what it was asked to open and goes away.
//!
//! A lock on a file in the data folder decides who came first. The system
//! releases it when the process ends, however that happens. What the later
//! instance was asked to open travels over a Unix domain socket, or over a
//! named pipe on Windows. Neither can be reached from another computer, nor
//! from a web page.

use std::{
    fmt,
    fs::{File, TryLockError},
    io,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    runtime::{self, Runtime},
    sync::oneshot,
    time::timeout,
};
use tracing::{debug, warn};

use crate::TorrentSource;

/// File in the data folder that the running instance keeps locked.
const LOCK_FILE: &str = "instance.lock";

/// How long a later instance keeps trying to reach the first one. An Amnis
/// that is quitting needs a moment to save its session, and after that the
/// profile is free to be claimed.
const PATIENCE: Duration = Duration::from_secs(5);

/// The pause between two attempts.
const RETRY_EVERY: Duration = Duration::from_millis(50);

/// How long one exchange between two instances may take.
const EXCHANGE_LIMIT: Duration = Duration::from_secs(2);

/// What every message starts with: a name, and the version of the format.
const MAGIC: &[u8; 6] = b"amnis\x01";

/// The reply to a message that was taken.
const TAKEN: u8 = 0x06;

/// The longest list of torrents a message may carry, in bytes.
const MAX_PAYLOAD: usize = 4 * 1024 * 1024;

/// Called, from another thread, when a request has arrived.
type Waker = Box<dyn Fn() + Send + Sync>;

/// What starting Amnis for a profile led to.
#[derive(Debug)]
pub enum Claim {
    /// No other Amnis is running for the profile: this one is it.
    First(Instance),
    /// Another Amnis is running, and has taken what this one was asked to
    /// open.
    Forwarded,
    /// Another Amnis holds the profile, but it did not take the request.
    Unresponsive,
}

/// Claims the profile kept in `data_dir`, or hands `sources` to the Amnis
/// that already has it.
///
/// The folder has to exist. An empty list is handed over as well: it asks the
/// running Amnis to show its window. Files have to be named by their full
/// path, as [`TorrentSource::from_argument`] does, because the other Amnis
/// may run in another folder.
pub fn claim(data_dir: &Path, sources: &[TorrentSource]) -> Claim {
    claim_within(data_dir, sources, PATIENCE)
}

fn claim_within(data_dir: &Path, sources: &[TorrentSource], patience: Duration) -> Claim {
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(data_dir.join(LOCK_FILE));
    let lock = match lock {
        Ok(lock) => lock,
        Err(error) => {
            warn!(%error, "the profile cannot be claimed, so nothing keeps a second Amnis out of it");
            return Claim::First(Instance::unguarded());
        }
    };

    let message = encode(sources);
    let deadline = Instant::now() + patience;
    let mut runtime = None;
    loop {
        match lock.try_lock() {
            Ok(()) => return Claim::First(Instance::listening(lock, data_dir)),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => {
                warn!(%error, "the profile cannot be claimed, so nothing keeps a second Amnis out of it");
                return Claim::First(Instance::unguarded());
            }
        }

        // Another Amnis holds the profile. It may be starting, and not
        // listening yet, or quitting, and about to let go of the profile.
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Claim::Unresponsive;
        }
        if runtime.is_none() {
            runtime = new_runtime()
                .inspect_err(|error| warn!(%error, "the running Amnis cannot be reached"))
                .ok();
        }
        if let Some(runtime) = &runtime {
            let limit = remaining.min(EXCHANGE_LIMIT);
            let delivery =
                runtime.block_on(async { timeout(limit, deliver(data_dir, &message)).await });
            match delivery {
                Ok(Ok(())) => return Claim::Forwarded,
                Ok(Err(error)) => debug!(%error, "the running Amnis did not take the request"),
                Err(_) => debug!("the running Amnis did not answer in time"),
            }
        }
        thread::sleep(RETRY_EVERY.min(deadline.saturating_duration_since(Instant::now())));
    }
}

/// The claim on a profile, and the way in for what an Amnis started later was
/// asked to open. The profile is free again once this is dropped.
pub struct Instance {
    requests: mpsc::Receiver<Vec<TorrentSource>>,
    waker: Arc<OnceLock<Waker>>,
    listening: Option<Listening>,
    /// The locked file. Closing it gives up the profile, so it comes after
    /// everything that still uses the profile.
    _lock: Option<File>,
}

/// The thread that takes requests, and the way to stop it.
struct Listening {
    stop: oneshot::Sender<()>,
    thread: thread::JoinHandle<()>,
}

impl Instance {
    /// An instance that has the profile and listens for requests, if it can.
    fn listening(lock: File, data_dir: &Path) -> Self {
        let (sender, requests) = mpsc::channel();
        let waker = Arc::new(OnceLock::new());
        let listening = listen(data_dir, sender, waker.clone())
            .inspect_err(|error| {
                warn!(%error, "torrents opened from other programs will not reach this Amnis");
            })
            .ok();
        Self {
            requests,
            waker,
            listening,
            _lock: Some(lock),
        }
    }

    /// An instance for a profile that could not be locked. It runs like the
    /// only one without knowing that it is.
    fn unguarded() -> Self {
        Self {
            requests: mpsc::channel().1,
            waker: Arc::new(OnceLock::new()),
            listening: None,
            _lock: None,
        }
    }

    /// Sets what is called when a request arrives. The call comes from
    /// another thread, and only the first function that is set is kept.
    pub fn on_request(&self, waker: impl Fn() + Send + Sync + 'static) {
        // Ignoring the result leaves the first function in place.
        let _ = self.waker.set(Box::new(waker));
    }

    /// What an Amnis started later was asked to open, if one came by since
    /// the last call. An empty list asks for the window and nothing else.
    pub fn next_request(&self) -> Option<Vec<TorrentSource>> {
        self.requests.try_recv().ok()
    }

    /// Stops taking requests while holding on to the profile.
    ///
    /// Call it when the application starts to quit: a torrent taken after
    /// that would be lost. An Amnis that is started in the meantime waits
    /// for the profile and opens the torrent itself.
    pub fn stop_listening(&mut self) {
        if let Some(listening) = self.listening.take() {
            drop(listening.stop);
            if listening.thread.join().is_err() {
                warn!("the thread that listens for other instances failed");
            }
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.stop_listening();
    }
}

impl fmt::Debug for Instance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Instance")
            .field("listening", &self.listening.is_some())
            .finish_non_exhaustive()
    }
}

fn new_runtime() -> io::Result<Runtime> {
    runtime::Builder::new_current_thread().enable_all().build()
}

/// Starts the thread that takes requests from later instances.
fn listen(
    data_dir: &Path,
    requests: mpsc::Sender<Vec<TorrentSource>>,
    waker: Arc<OnceLock<Waker>>,
) -> io::Result<Listening> {
    let runtime = new_runtime()?;
    let listener = {
        let _context = runtime.enter();
        transport::Listener::bind(data_dir)?
    };
    let (stop, stopped) = oneshot::channel();
    let thread = thread::Builder::new()
        .name("amnis-instance".to_owned())
        .spawn(move || runtime.block_on(serve(listener, requests, waker, stopped)))?;
    Ok(Listening { stop, thread })
}

/// Lets callers in until `stopped` is dropped or answered.
async fn serve(
    mut listener: transport::Listener,
    requests: mpsc::Sender<Vec<TorrentSource>>,
    waker: Arc<OnceLock<Waker>>,
    mut stopped: oneshot::Receiver<()>,
) {
    loop {
        let mut stream = tokio::select! {
            _ = &mut stopped => break,
            accepted = listener.accept() => match accepted {
                Ok(stream) => stream,
                Err(error) => {
                    debug!(%error, "a caller could not be let in");
                    // Whatever is wrong may last, and must not spin.
                    tokio::time::sleep(RETRY_EVERY).await;
                    continue;
                }
            },
        };
        // Each caller is answered on its own, so that one that says nothing
        // does not hold up the next.
        let (requests, waker) = (requests.clone(), waker.clone());
        tokio::spawn(async move {
            match timeout(EXCHANGE_LIMIT, answer(&mut stream, &requests, &waker)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => debug!(%error, "a request was not taken"),
                Err(_) => debug!("a request took too long and was dropped"),
            }
        });
    }
}

/// Takes the request of one caller and tells it so.
async fn answer<S>(
    stream: &mut S,
    requests: &mpsc::Sender<Vec<TorrentSource>>,
    waker: &OnceLock<Waker>,
) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let sources = read_message(stream).await?;
    requests
        .send(sources)
        .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "nobody is left to take it"))?;
    if let Some(wake) = waker.get() {
        wake();
    }
    stream.write_all(&[TAKEN]).await?;
    stream.flush().await?;
    // The caller hangs up once it has the reply. Hanging up first could take
    // the reply away before it is read, so the end of the call is waited for
    // and what it brings does not matter.
    let _ = stream.read(&mut [0]).await;
    Ok(())
}

/// Hands a message to the Amnis that holds the profile.
async fn deliver(data_dir: &Path, message: &[u8]) -> io::Result<()> {
    let mut stream = transport::connect(data_dir).await?;
    stream.write_all(message).await?;
    stream.flush().await?;
    let mut reply = [0];
    stream.read_exact(&mut reply).await?;
    if reply[0] == TAKEN {
        Ok(())
    } else {
        Err(invalid("the reply is not one Amnis gives"))
    }
}

/// Writes `sources` the way they travel between two instances: the magic
/// bytes, the length of what follows, then one entry for each source. An
/// entry is a letter for its kind, its text, and a zero byte.
fn encode(sources: &[TorrentSource]) -> Vec<u8> {
    let mut payload = Vec::new();
    for source in sources {
        let (kind, text) = match source {
            TorrentSource::Magnet(link) => (b'm', link.as_bytes().to_vec()),
            TorrentSource::Url(url) => (b'u', url.as_bytes().to_vec()),
            TorrentSource::File(path) => match path_to_bytes(path) {
                Some(bytes) => (b'f', bytes),
                None => {
                    warn!(path = %path.display(), "the path cannot be handed over");
                    continue;
                }
            },
        };
        // Nothing the system passes to a program holds a zero byte.
        if text.contains(&0) {
            continue;
        }
        if payload.len() + text.len() + 2 > MAX_PAYLOAD {
            warn!("too many torrents to hand over at once, the rest is left out");
            break;
        }
        payload.push(kind);
        payload.extend(text);
        payload.push(0);
    }
    let mut message = MAGIC.to_vec();
    // The payload is kept under a limit that fits in 32 bits.
    message.extend((payload.len() as u32).to_le_bytes());
    message.extend(payload);
    message
}

/// Reads one message. It comes from another program, so nothing in it is
/// taken on trust.
async fn read_message<S>(stream: &mut S) -> io::Result<Vec<TorrentSource>>
where
    S: AsyncRead + Unpin,
{
    let mut magic = [0; MAGIC.len()];
    stream.read_exact(&mut magic).await?;
    if &magic != MAGIC {
        return Err(invalid("not a message from Amnis"));
    }
    let length = stream.read_u32_le().await? as usize;
    if length > MAX_PAYLOAD {
        return Err(invalid("the message is too long"));
    }
    let mut payload = vec![0; length];
    stream.read_exact(&mut payload).await?;
    Ok(decode(&payload))
}

/// Reads the entries of a message, leaving out whatever does not name a
/// torrent the way a command line argument would.
fn decode(payload: &[u8]) -> Vec<TorrentSource> {
    payload
        .split(|byte| *byte == 0)
        .filter_map(|entry| {
            let (kind, text) = entry.split_first()?;
            match kind {
                b'm' | b'u' => {
                    let text = std::str::from_utf8(text).ok()?;
                    match (kind, TorrentSource::parse(text)?) {
                        (b'm', TorrentSource::Magnet(link)) if link == text => {
                            Some(TorrentSource::Magnet(link))
                        }
                        (b'u', TorrentSource::Url(url)) if url == text => {
                            Some(TorrentSource::Url(url))
                        }
                        _ => None,
                    }
                }
                b'f' => {
                    let path = path_from_bytes(text)?;
                    // A relative path would be read against the folder this
                    // instance happens to run in.
                    path.is_absolute()
                        .then(|| TorrentSource::from_path(&path))
                        .flatten()
                }
                _ => None,
            }
        })
        .collect()
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

#[cfg(unix)]
fn path_to_bytes(path: &Path) -> Option<Vec<u8>> {
    use std::os::unix::ffi::OsStrExt as _;

    Some(path.as_os_str().as_bytes().to_vec())
}

#[cfg(unix)]
fn path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};

    Some(PathBuf::from(OsStr::from_bytes(bytes)))
}

// Away from Unix a path is made of 16-bit units that need not be text. One
// that is not text cannot be written as bytes without unsafe code, and is
// rare enough to be left out.
#[cfg(not(unix))]
fn path_to_bytes(path: &Path) -> Option<Vec<u8>> {
    path.to_str().map(|text| text.as_bytes().to_vec())
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    std::str::from_utf8(bytes).ok().map(PathBuf::from)
}

/// The Unix domain socket that the first instance listens on.
///
/// It lives in the data folder, which belongs to the user, and is closed to
/// everybody else.
#[cfg(unix)]
mod transport {
    use std::{
        fs, io,
        os::unix::fs::PermissionsExt as _,
        path::{Path, PathBuf},
    };

    use tokio::net::{UnixListener, UnixStream};

    const SOCKET: &str = "instance.sock";

    pub struct Listener {
        socket: UnixListener,
        path: PathBuf,
    }

    impl Listener {
        /// Call it inside a runtime, and only while holding the profile.
        pub fn bind(data_dir: &Path) -> io::Result<Self> {
            let path = data_dir.join(SOCKET);
            // A socket that is still there was left by an Amnis that did not
            // get to tidy up, and its name cannot be used until it is gone.
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let socket = UnixListener::bind(&path)?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
            Ok(Self { socket, path })
        }

        pub async fn accept(&mut self) -> io::Result<UnixStream> {
            self.socket.accept().await.map(|(stream, _)| stream)
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            // Nothing is lost if it stays: the next instance removes it.
            let _ = fs::remove_file(&self.path);
        }
    }

    pub async fn connect(data_dir: &Path) -> io::Result<UnixStream> {
        UnixStream::connect(data_dir.join(SOCKET)).await
    }
}

/// The named pipe that the first instance listens on.
///
/// The system lets nobody but the user who made a pipe write to it. Pipes
/// share one list of names across the whole computer, though, so another
/// user could make a pipe under an expected name first and pass for Amnis.
/// The name is therefore random, and written to a file in the data folder
/// for later instances to read.
#[cfg(windows)]
mod transport {
    use std::{
        fs, io,
        path::{Path, PathBuf},
    };

    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };

    /// File in the data folder that holds the name of the pipe.
    const NAME_FILE: &str = "instance.pipe";

    /// What the name of the pipe starts with.
    const PREFIX: &str = r"\\.\pipe\amnis-";

    pub struct Listener {
        name: String,
        name_file: PathBuf,
        /// The end of the pipe that the next caller connects to.
        free: NamedPipeServer,
    }

    impl Listener {
        /// Call it inside a runtime, and only while holding the profile.
        pub fn bind(data_dir: &Path) -> io::Result<Self> {
            let mut random = [0; 16];
            getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
            let random: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
            let name = format!("{PREFIX}{random}");
            let free = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&name)?;
            let name_file = data_dir.join(NAME_FILE);
            fs::write(&name_file, &name)?;
            Ok(Self {
                name,
                name_file,
                free,
            })
        }

        pub async fn accept(&mut self) -> io::Result<NamedPipeServer> {
            if let Err(error) = self.free.connect().await {
                // Whoever is on the other end is let go, so that this end is
                // free for the next caller.
                let _ = self.free.disconnect();
                return Err(error);
            }
            // The next caller has to find an end to connect to, so a new one
            // is made before this one is put to use.
            let next = ServerOptions::new().create(&self.name)?;
            Ok(std::mem::replace(&mut self.free, next))
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            // Nothing is lost if it stays: the next instance writes it anew.
            let _ = fs::remove_file(&self.name_file);
        }
    }

    pub async fn connect(data_dir: &Path) -> io::Result<NamedPipeClient> {
        let name = fs::read_to_string(data_dir.join(NAME_FILE))?;
        if !name.starts_with(PREFIX) {
            return Err(super::invalid("the file does not name a pipe of Amnis"));
        }
        ClientOptions::new().open(name)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tempfile::TempDir;

    use super::*;

    /// Long enough to tell that nobody answers, in a test.
    const BRIEFLY: Duration = Duration::from_millis(300);

    const MAGNET: &str = "magnet:?xt=urn:btih:cab507494d02ebb1178b38f2e9d7be299c86b862&dn=Ubuntu";

    fn profile() -> TempDir {
        tempfile::tempdir().expect("a temporary folder")
    }

    /// A magnet link, an address and a file, the three things that can be
    /// handed over.
    fn torrents(profile: &TempDir) -> Vec<TorrentSource> {
        vec![
            TorrentSource::Magnet(MAGNET.to_owned()),
            TorrentSource::Url("https://example.org/debian.torrent".to_owned()),
            TorrentSource::File(profile.path().join("My Files").join("debian 13.torrent")),
        ]
    }

    fn first(profile: &TempDir) -> Instance {
        match claim_within(profile.path(), &[], BRIEFLY) {
            Claim::First(instance) => instance,
            other => panic!("expected to be the first instance, got {other:?}"),
        }
    }

    /// Waits for a request the way the interface does, by asking again.
    fn request(instance: &Instance) -> Vec<TorrentSource> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(sources) = instance.next_request() {
                return sources;
            }
            assert!(Instant::now() < deadline, "no request arrived");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Says `bytes` to the instance of `profile`, and returns what it says
    /// back before either side hangs up.
    fn say(profile: &TempDir, bytes: &[u8]) -> Vec<u8> {
        let runtime = new_runtime().expect("a runtime");
        runtime.block_on(async {
            let mut stream = transport::connect(profile.path())
                .await
                .expect("a connection");
            stream.write_all(bytes).await.expect("written");
            let mut reply = [0; 16];
            // An instance that wants nothing of it hangs up, which may show
            // as an error on this end.
            let read = timeout(Duration::from_secs(10), stream.read(&mut reply)).await;
            let length = read.expect("an answer or the end").unwrap_or(0);
            reply[..length].to_vec()
        })
    }

    #[test]
    fn the_first_amnis_claims_the_profile() {
        let profile = profile();
        let instance = first(&profile);
        assert_eq!(instance.next_request(), None);
    }

    #[test]
    fn a_later_amnis_hands_its_torrents_to_the_first() {
        let profile = profile();
        let instance = first(&profile);
        let woken = Arc::new(AtomicUsize::new(0));
        instance.on_request({
            let woken = woken.clone();
            move || {
                woken.fetch_add(1, Ordering::SeqCst);
            }
        });

        let torrents = torrents(&profile);
        let later = claim(profile.path(), &torrents);

        assert!(matches!(later, Claim::Forwarded), "got {later:?}");
        assert_eq!(request(&instance), torrents);
        assert_eq!(woken.load(Ordering::SeqCst), 1);
        assert_eq!(instance.next_request(), None);
    }

    #[test]
    fn a_later_amnis_with_nothing_to_open_still_reaches_the_first() {
        let profile = profile();
        let instance = first(&profile);

        let later = claim(profile.path(), &[]);

        assert!(matches!(later, Claim::Forwarded), "got {later:?}");
        assert_eq!(request(&instance), []);
    }

    #[test]
    fn every_later_amnis_is_heard() {
        let profile = profile();
        let instance = first(&profile);

        for name in ["one", "two", "three"] {
            let torrent = TorrentSource::File(profile.path().join(name).with_extension("torrent"));
            let later = claim(profile.path(), std::slice::from_ref(&torrent));
            assert!(matches!(later, Claim::Forwarded), "got {later:?}");
            assert_eq!(request(&instance), [torrent]);
        }
    }

    #[test]
    fn each_profile_has_an_instance_of_its_own() {
        let (here, there) = (profile(), profile());
        let _first_here = first(&here);
        let _first_there = first(&there);
    }

    #[test]
    fn the_profile_is_free_once_the_first_amnis_is_gone() {
        let profile = profile();
        drop(first(&profile));

        let instance = first(&profile);
        let later = claim(profile.path(), &[]);
        assert!(matches!(later, Claim::Forwarded), "got {later:?}");
        assert_eq!(request(&instance), []);
    }

    #[test]
    fn an_amnis_that_does_not_answer_is_reported() {
        let profile = profile();
        // Something holds the profile and does not listen.
        let lock = File::create(profile.path().join(LOCK_FILE)).expect("the lock file");
        lock.try_lock().expect("the lock");

        let later = claim_within(profile.path(), &[], BRIEFLY);

        assert!(matches!(later, Claim::Unresponsive), "got {later:?}");
    }

    #[test]
    fn an_amnis_that_is_quitting_keeps_the_profile_and_takes_nothing() {
        let profile = profile();
        let mut instance = first(&profile);
        instance.stop_listening();

        let later = claim_within(profile.path(), &torrents(&profile), BRIEFLY);
        assert!(matches!(later, Claim::Unresponsive), "got {later:?}");
        assert_eq!(instance.next_request(), None);

        drop(instance);
        first(&profile);
    }

    #[test]
    fn a_later_amnis_takes_over_from_one_that_quits_in_time() {
        let profile = profile();
        let mut instance = first(&profile);
        instance.stop_listening();
        let quitting = thread::spawn(move || {
            thread::sleep(BRIEFLY);
            drop(instance);
        });

        let later = claim(profile.path(), &torrents(&profile));

        assert!(matches!(later, Claim::First(_)), "got {later:?}");
        quitting.join().expect("the first instance quits");
    }

    #[test]
    fn what_is_not_a_message_gets_no_reply() {
        let profile = profile();
        let instance = first(&profile);

        assert!(say(&profile, b"GET / HTTP/1.1\r\n\r\n").is_empty());
        assert_eq!(instance.next_request(), None);

        // The instance goes on listening.
        let later = claim(profile.path(), &[]);
        assert!(matches!(later, Claim::Forwarded), "got {later:?}");
    }

    #[test]
    fn a_caller_that_says_nothing_does_not_hold_up_the_next() {
        let profile = profile();
        let instance = first(&profile);
        let runtime = new_runtime().expect("a runtime");
        let _silent = runtime
            .block_on(transport::connect(profile.path()))
            .expect("a connection");

        let asked = Instant::now();
        let later = claim(profile.path(), &[]);

        assert!(matches!(later, Claim::Forwarded), "got {later:?}");
        assert_eq!(request(&instance), []);
        // The silent caller is given up on after this long, and the one after
        // it must not have waited for that.
        assert!(asked.elapsed() < EXCHANGE_LIMIT);
    }

    #[test]
    fn a_message_is_answered_once_it_is_taken() {
        let profile = profile();
        let instance = first(&profile);
        let torrents = torrents(&profile);

        assert_eq!(say(&profile, &encode(&torrents)), [TAKEN]);
        assert_eq!(request(&instance), torrents);
    }

    #[test]
    fn a_message_that_claims_to_be_too_long_is_refused() {
        let mut message = MAGIC.to_vec();
        message.extend((MAX_PAYLOAD as u32 + 1).to_le_bytes());

        let runtime = new_runtime().expect("a runtime");
        let error = runtime
            .block_on(read_message(&mut message.as_slice()))
            .expect_err("refused");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_message_that_ends_early_is_refused() {
        let profile = profile();
        let mut message = encode(&torrents(&profile));
        message.truncate(message.len() - 1);

        let runtime = new_runtime().expect("a runtime");
        let error = runtime
            .block_on(read_message(&mut message.as_slice()))
            .expect_err("refused");
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn entries_that_do_not_name_a_torrent_are_left_out() {
        let profile = profile();
        let file = profile.path().join("debian.torrent");
        let entry = |kind: u8, text: &str| {
            let mut entry = vec![kind];
            entry.extend(text.as_bytes());
            entry.push(0);
            entry
        };
        let payload = [
            // A magnet link that is none, and one that is.
            entry(b'm', "hello"),
            entry(b'm', MAGNET),
            // A link sent as the wrong kind, and text around a link.
            entry(b'u', MAGNET),
            entry(b'm', &format!("see {MAGNET}")),
            // A file that is not a torrent, a relative path, and a torrent.
            entry(b'f', &profile.path().join("notes.txt").to_string_lossy()),
            entry(b'f', "debian.torrent"),
            entry(b'f', &file.to_string_lossy()),
            // A kind nobody knows, and bytes that are not text.
            entry(b'x', MAGNET),
            vec![b'm', 0xff, 0xfe, 0],
        ]
        .concat();

        assert_eq!(
            decode(&payload),
            [
                TorrentSource::Magnet(MAGNET.to_owned()),
                TorrentSource::File(file)
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_file_name_that_is_not_text_is_handed_over_as_it_is() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};

        let profile = profile();
        let name = OsStr::from_bytes(b"caf\xe9.torrent");
        let torrent = TorrentSource::File(profile.path().join(name));

        let runtime = new_runtime().expect("a runtime");
        let message = encode(std::slice::from_ref(&torrent));
        let read = runtime
            .block_on(read_message(&mut message.as_slice()))
            .expect("a message");
        assert_eq!(read, [torrent]);
    }

    #[cfg(unix)]
    #[test]
    fn the_socket_is_closed_to_other_users() {
        use std::os::unix::fs::PermissionsExt as _;

        let profile = profile();
        let _instance = first(&profile);

        let socket = std::fs::metadata(profile.path().join("instance.sock")).expect("the socket");
        assert_eq!(socket.permissions().mode() & 0o777, 0o600);
    }
}
