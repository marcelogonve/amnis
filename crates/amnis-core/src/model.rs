//! Plain data shared between the engine and any front end.

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use bytes::Bytes;

/// Identifier of a torrent inside the running session.
///
/// Identifiers grow monotonically, so a larger one means a more recently
/// added torrent.
pub type TorrentId = usize;

/// What a torrent is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TorrentStatus {
    /// Verifying data that is already on disk.
    Checking,
    /// Running and still missing selected data.
    Downloading,
    /// Running with every selected file complete.
    Seeding,
    /// Stopped by the user.
    Paused,
    /// Stopped by a failure; see [`TorrentSnapshot::error`].
    Error,
}

/// One file inside a torrent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// Path relative to the torrent's output folder, using `/` separators.
    pub path: String,
    pub length: u64,
    /// Padding files only exist to align pieces and are never shown.
    pub padding: bool,
}

/// The parts of a torrent that never change once it has been added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentInfo {
    pub info_hash: String,
    pub name: String,
    pub magnet: String,
    /// Folder the torrent's files are written under.
    pub output_dir: PathBuf,
    pub files: Vec<FileEntry>,
}

impl TorrentInfo {
    /// The path a user expects to land on when asking where the download is:
    /// the file itself for single-file torrents, the folder otherwise.
    pub fn primary_path(&self) -> PathBuf {
        let mut visible = self.files.iter().filter(|file| !file.padding);
        match (visible.next(), visible.next()) {
            (Some(only), None) => self.output_dir.join(&only.path),
            _ => self.output_dir.clone(),
        }
    }
}

/// Peer counters for one torrent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PeerCounts {
    /// Peers with an established connection.
    pub connected: u32,
    /// Peers currently being dialled.
    pub connecting: u32,
    /// Every peer address learned so far.
    pub seen: u32,
}

/// The state of one torrent at a point in time.
#[derive(Debug, Clone)]
pub struct TorrentSnapshot {
    pub id: TorrentId,
    pub info: Arc<TorrentInfo>,
    pub status: TorrentStatus,
    /// Every selected file is complete.
    pub finished: bool,
    pub error: Option<String>,
    /// Size of the selected files, or of the whole torrent while checking.
    pub total_bytes: u64,
    pub progress_bytes: u64,
    /// Bytes downloaded and verified since the torrent was last started.
    pub downloaded_bytes: u64,
    /// Bytes uploaded since the torrent was last started.
    pub uploaded_bytes: u64,
    /// Bytes per second.
    pub download_speed: u64,
    /// Bytes per second.
    pub upload_speed: u64,
    pub eta: Option<Duration>,
    pub peers: PeerCounts,
    /// Bytes on disk per file, indexed like [`TorrentInfo::files`]. Empty
    /// while the torrent is checking.
    pub file_progress: Vec<u64>,
    /// Whether each file is selected for download, indexed like
    /// [`TorrentInfo::files`].
    pub file_selected: Vec<bool>,
}

impl TorrentSnapshot {
    /// Completion between 0 and 1.
    pub fn fraction(&self) -> f32 {
        fraction(self.progress_bytes, self.total_bytes)
    }

    pub fn is_paused(&self) -> bool {
        self.status == TorrentStatus::Paused
    }

    /// Whether the torrent can be paused in its current state.
    pub fn can_pause(&self) -> bool {
        matches!(
            self.status,
            TorrentStatus::Checking | TorrentStatus::Downloading | TorrentStatus::Seeding
        )
    }

    /// Whether the torrent can be started in its current state.
    pub fn can_resume(&self) -> bool {
        matches!(self.status, TorrentStatus::Paused | TorrentStatus::Error)
    }
}

/// Completion between 0 and 1 that tolerates an unknown total.
pub fn fraction(progress: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    (progress as f64 / total as f64).clamp(0.0, 1.0) as f32
}

/// Lifecycle of the engine itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum EngineState {
    /// The session is still being created or restored.
    #[default]
    Starting,
    Running,
    /// The session could not be created; the message explains why.
    Failed(String),
}

/// Everything a front end needs to draw, captured at one instant.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub state: EngineState,
    pub torrents: Vec<TorrentSnapshot>,
    /// Bytes per second across all torrents.
    pub download_speed: u64,
    /// Bytes per second across all torrents.
    pub upload_speed: u64,
    /// Port accepting incoming peer connections, if any.
    pub listen_port: Option<u16>,
    /// Nodes in the DHT routing table, or `None` when DHT is disabled.
    pub dht_nodes: Option<usize>,
    /// A non-fatal problem found while starting, such as a busy port.
    pub warning: Option<String>,
}

impl Snapshot {
    pub fn torrent(&self, id: TorrentId) -> Option<&TorrentSnapshot> {
        self.torrents.iter().find(|torrent| torrent.id == id)
    }
}

/// The contents of a torrent, resolved before the user commits to adding it.
#[derive(Debug, Clone)]
pub struct Preview {
    /// The request this preview answers; see [`crate::Command::Inspect`].
    pub request: u64,
    pub name: String,
    pub info_hash: String,
    pub total_bytes: u64,
    pub files: Vec<FileEntry>,
    /// Folder created under the chosen destination for multi-file torrents.
    pub subfolder: Option<PathBuf>,
    /// Files requested by the source itself, for example by a magnet link.
    pub preselected: Option<Vec<usize>>,
    /// The torrent is already part of the session.
    pub already_added: bool,
    pub(crate) torrent: Bytes,
    pub(crate) peers: Vec<SocketAddr>,
}

impl Preview {
    /// Where the torrent would be written if `base` is chosen as destination.
    pub fn output_dir(&self, base: &Path) -> PathBuf {
        match &self.subfolder {
            Some(subfolder) => base.join(subfolder),
            None => base.to_path_buf(),
        }
    }

    /// Turns the preview into a request to download it.
    ///
    /// `only_files` lists the file indices to download; `None` means all.
    pub fn into_request(
        self,
        base: &Path,
        only_files: Option<Vec<usize>>,
        paused: bool,
    ) -> AddRequest {
        AddRequest {
            output_dir: self.output_dir(base),
            torrent: self.torrent,
            peers: self.peers,
            only_files,
            paused,
        }
    }
}

#[cfg(feature = "test-util")]
impl Preview {
    /// Builds a preview without a session behind it.
    ///
    /// The result carries no torrent data, so it can be shown and turned
    /// into a request but a real engine would refuse to add it.
    pub fn fake(request: u64, name: &str, files: Vec<FileEntry>) -> Self {
        let multiple = files.iter().filter(|file| !file.padding).count() > 1;
        Self {
            request,
            name: name.to_owned(),
            info_hash: "0".repeat(40),
            total_bytes: files.iter().map(|file| file.length).sum(),
            files,
            subfolder: multiple.then(|| PathBuf::from(name)),
            preselected: None,
            already_added: false,
            torrent: Bytes::new(),
            peers: Vec::new(),
        }
    }
}

/// A fully specified request to add a torrent to the session.
#[derive(Debug, Clone)]
pub struct AddRequest {
    pub(crate) torrent: Bytes,
    /// Peers to try first, on top of whatever trackers and DHT return.
    pub peers: Vec<SocketAddr>,
    /// Folder the files are written under.
    pub output_dir: PathBuf,
    /// File indices to download; `None` means all.
    pub only_files: Option<Vec<usize>>,
    /// Add without starting.
    pub paused: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(files: &[(&str, bool)]) -> TorrentInfo {
        TorrentInfo {
            info_hash: String::new(),
            name: "example".into(),
            magnet: String::new(),
            output_dir: PathBuf::from("/downloads"),
            files: files
                .iter()
                .map(|(path, padding)| FileEntry {
                    path: (*path).to_owned(),
                    length: 1,
                    padding: *padding,
                })
                .collect(),
        }
    }

    #[test]
    fn fraction_handles_unknown_totals() {
        assert_eq!(fraction(0, 0), 0.0);
        assert_eq!(fraction(5, 10), 0.5);
        assert_eq!(fraction(20, 10), 1.0);
    }

    #[test]
    fn primary_path_points_at_a_lone_file() {
        let info = info(&[("movie.mkv", false)]);
        assert_eq!(info.primary_path(), PathBuf::from("/downloads/movie.mkv"));
    }

    #[test]
    fn primary_path_ignores_padding_files() {
        let info = info(&[("movie.mkv", false), (".pad/0", true)]);
        assert_eq!(info.primary_path(), PathBuf::from("/downloads/movie.mkv"));
    }

    #[test]
    fn primary_path_is_the_folder_for_several_files() {
        let info = info(&[("a.txt", false), ("b.txt", false)]);
        assert_eq!(info.primary_path(), PathBuf::from("/downloads"));
    }
}
