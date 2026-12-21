//! Turning torrent state into the words and colours shown to the user.
//!
//! Everything here is pure, so the wording can be tested without a window.

use amnis_core::{TorrentSnapshot, TorrentStatus, format};
use eframe::egui::Color32;

use crate::theme::Palette;

/// Which torrents the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Filter {
    All,
    /// Incomplete and running.
    Downloading,
    /// Every selected file is on disk, whether still seeding or not.
    Completed,
    /// Incomplete and stopped, by the user or by an error.
    Paused,
}

impl Filter {
    pub const ALL: [Self; 4] = [Self::All, Self::Downloading, Self::Completed, Self::Paused];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Downloading => "Downloading",
            Self::Completed => "Completed",
            Self::Paused => "Paused",
        }
    }

    pub fn matches(self, torrent: &TorrentSnapshot) -> bool {
        let running = matches!(
            torrent.status,
            TorrentStatus::Downloading | TorrentStatus::Checking
        );
        match self {
            Self::All => true,
            Self::Downloading => !torrent.finished && running,
            Self::Completed => torrent.finished,
            Self::Paused => !torrent.finished && !running,
        }
    }
}

/// Whether a torrent's name contains the search text, ignoring case.
pub fn matches_search(torrent: &TorrentSnapshot, search: &str) -> bool {
    let search = search.trim();
    search.is_empty()
        || torrent
            .info
            .name
            .to_lowercase()
            .contains(&search.to_lowercase())
}

/// The mood a torrent's state is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Making progress.
    Active,
    /// Verifying data.
    Busy,
    /// Complete.
    Done,
    /// Stopped by the user.
    Idle,
    /// Stopped by a failure.
    Problem,
}

impl Tone {
    pub fn of(torrent: &TorrentSnapshot) -> Self {
        match torrent.status {
            TorrentStatus::Checking => Self::Busy,
            TorrentStatus::Downloading => Self::Active,
            TorrentStatus::Seeding => Self::Done,
            TorrentStatus::Paused if torrent.finished => Self::Done,
            TorrentStatus::Paused => Self::Idle,
            TorrentStatus::Error => Self::Problem,
        }
    }

    pub fn color(self, palette: &Palette) -> Color32 {
        match self {
            Self::Active => palette.accent,
            Self::Busy => palette.warning,
            Self::Done => palette.success,
            Self::Idle => palette.text_faint,
            Self::Problem => palette.danger,
        }
    }
}

/// A one-word description of what a torrent is doing.
pub fn status_label(torrent: &TorrentSnapshot) -> &'static str {
    match torrent.status {
        TorrentStatus::Checking => "Checking",
        TorrentStatus::Downloading => "Downloading",
        TorrentStatus::Seeding => "Seeding",
        TorrentStatus::Paused if torrent.finished => "Completed",
        TorrentStatus::Paused => "Paused",
        TorrentStatus::Error => "Error",
    }
}

/// The two short texts under a torrent's name in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowText {
    /// Progress, shown on the left.
    pub left: String,
    /// Activity, shown on the right. May be empty.
    pub right: String,
}

pub fn row_text(torrent: &TorrentSnapshot) -> RowText {
    let total = format::bytes(torrent.total_bytes);
    let progress = format!(
        "{} of {total} · {}",
        format::bytes(torrent.progress_bytes),
        format::percent(torrent.fraction())
    );
    match torrent.status {
        TorrentStatus::Checking => RowText {
            left: format!("Checking files · {}", format::percent(torrent.fraction())),
            right: String::new(),
        },
        TorrentStatus::Downloading => RowText {
            left: match torrent.eta {
                Some(eta) => format!("{progress} · {} left", format::duration(eta)),
                None => progress,
            },
            right: if torrent.peers.connected == 0 {
                if torrent.peers.seen == 0 {
                    "Looking for peers".to_owned()
                } else {
                    "Connecting to peers".to_owned()
                }
            } else {
                format!(
                    "↓ {}   ↑ {}   {}",
                    format::speed(torrent.download_speed),
                    format::speed(torrent.upload_speed),
                    peers(torrent.peers.connected)
                )
            },
        },
        TorrentStatus::Seeding => RowText {
            left: format!("{total} · Seeding"),
            right: format!(
                "↑ {}   {}",
                format::speed(torrent.upload_speed),
                peers(torrent.peers.connected)
            ),
        },
        TorrentStatus::Paused if torrent.finished => RowText {
            left: format!("{total} · Completed"),
            right: String::new(),
        },
        TorrentStatus::Paused => RowText {
            left: format!("{progress} · Paused"),
            right: String::new(),
        },
        TorrentStatus::Error => RowText {
            left: match &torrent.error {
                Some(error) => format!("Error · {}", first_line(error)),
                None => "Error".to_owned(),
            },
            right: String::new(),
        },
    }
}

/// A count of peers with the right plural.
pub fn peers(count: u32) -> String {
    if count == 1 {
        "1 peer".to_owned()
    } else {
        format!("{count} peers")
    }
}

/// A count of torrents with the right plural.
pub fn torrents(count: usize) -> String {
    match count {
        0 => "No torrents".to_owned(),
        1 => "1 torrent".to_owned(),
        _ => format!("{count} torrents"),
    }
}

/// A count of files with the right plural.
pub fn files(count: usize) -> String {
    if count == 1 {
        "1 file".to_owned()
    } else {
        format!("{count} files")
    }
}

/// The first line of a message, which is the part worth a single row.
pub fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("").trim()
}

/// A path with the home folder shortened to `~`, as file managers show it.
pub fn short_path(path: &std::path::Path, home: Option<&std::path::Path>) -> String {
    if let Some(relative) = home.and_then(|home| path.strip_prefix(home).ok()) {
        if relative.as_os_str().is_empty() {
            return "~".to_owned();
        }
        return format!("~{}{}", std::path::MAIN_SEPARATOR, relative.display());
    }
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use std::{path::Path, sync::Arc, time::Duration};

    use amnis_core::{PeerCounts, TorrentInfo};

    use super::*;

    fn torrent(status: TorrentStatus, finished: bool) -> TorrentSnapshot {
        TorrentSnapshot {
            id: 1,
            info: Arc::new(TorrentInfo {
                info_hash: "0".repeat(40),
                name: "Debian 13 netinst".to_owned(),
                magnet: String::new(),
                output_dir: "/downloads".into(),
                files: Vec::new(),
            }),
            status,
            finished,
            error: None,
            total_bytes: 4_000_000_000,
            progress_bytes: if finished {
                4_000_000_000
            } else {
                1_000_000_000
            },
            downloaded_bytes: 0,
            uploaded_bytes: 0,
            download_speed: 3_400_000,
            upload_speed: 120_000,
            eta: Some(Duration::from_secs(840)),
            peers: PeerCounts {
                connected: 12,
                connecting: 3,
                seen: 240,
            },
            file_progress: Vec::new(),
            file_selected: Vec::new(),
        }
    }

    #[test]
    fn every_torrent_lands_in_exactly_one_specific_filter() {
        let cases = [
            (TorrentStatus::Checking, false, Filter::Downloading),
            (TorrentStatus::Downloading, false, Filter::Downloading),
            (TorrentStatus::Seeding, true, Filter::Completed),
            (TorrentStatus::Paused, true, Filter::Completed),
            (TorrentStatus::Paused, false, Filter::Paused),
            (TorrentStatus::Error, false, Filter::Paused),
        ];
        for (status, finished, expected) in cases {
            let torrent = torrent(status, finished);
            assert!(Filter::All.matches(&torrent));
            let specific: Vec<Filter> = Filter::ALL
                .into_iter()
                .filter(|filter| *filter != Filter::All && filter.matches(&torrent))
                .collect();
            assert_eq!(specific, [expected], "{status:?} finished={finished}");
        }
    }

    #[test]
    fn search_ignores_case_and_surrounding_space() {
        let torrent = torrent(TorrentStatus::Downloading, false);
        assert!(matches_search(&torrent, ""));
        assert!(matches_search(&torrent, "  debian "));
        assert!(matches_search(&torrent, "NETINST"));
        assert!(!matches_search(&torrent, "ubuntu"));
    }

    #[test]
    fn a_download_shows_progress_speed_and_time_left() {
        let text = row_text(&torrent(TorrentStatus::Downloading, false));
        assert_eq!(text.left, "1.00 GB of 4.00 GB · 25% · 14 min left");
        assert_eq!(text.right, "↓ 3.40 MB/s   ↑ 120 KB/s   12 peers");
    }

    #[test]
    fn a_download_without_peers_says_what_it_is_waiting_for() {
        let mut torrent = torrent(TorrentStatus::Downloading, false);
        torrent.eta = None;
        torrent.peers = PeerCounts {
            connected: 0,
            connecting: 4,
            seen: 9,
        };
        assert_eq!(row_text(&torrent).left, "1.00 GB of 4.00 GB · 25%");
        assert_eq!(row_text(&torrent).right, "Connecting to peers");
        torrent.peers = PeerCounts::default();
        assert_eq!(row_text(&torrent).right, "Looking for peers");
    }

    #[test]
    fn finished_torrents_drop_the_progress_detail() {
        let seeding = row_text(&torrent(TorrentStatus::Seeding, true));
        assert_eq!(seeding.left, "4.00 GB · Seeding");
        assert_eq!(seeding.right, "↑ 120 KB/s   12 peers");
        let completed = row_text(&torrent(TorrentStatus::Paused, true));
        assert_eq!(completed.left, "4.00 GB · Completed");
        assert_eq!(completed.right, "");
    }

    #[test]
    fn stopped_torrents_say_why() {
        let paused = row_text(&torrent(TorrentStatus::Paused, false));
        assert_eq!(paused.left, "1.00 GB of 4.00 GB · 25% · Paused");
        let mut failed = torrent(TorrentStatus::Error, false);
        failed.error = Some("disk full\ncaused by: no space left".to_owned());
        assert_eq!(row_text(&failed).left, "Error · disk full");
        assert_eq!(status_label(&failed), "Error");
        assert_eq!(Tone::of(&failed), Tone::Problem);
    }

    #[test]
    fn counts_use_the_right_plural() {
        assert_eq!(peers(1), "1 peer");
        assert_eq!(peers(0), "0 peers");
        assert_eq!(torrents(0), "No torrents");
        assert_eq!(torrents(1), "1 torrent");
        assert_eq!(torrents(7), "7 torrents");
        assert_eq!(files(1), "1 file");
        assert_eq!(files(2), "2 files");
    }

    #[test]
    fn paths_under_home_are_shortened() {
        let home = Path::new("/Users/me");
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            short_path(Path::new("/Users/me/Downloads"), Some(home)),
            format!("~{sep}Downloads")
        );
        assert_eq!(short_path(home, Some(home)), "~");
        assert_eq!(
            short_path(Path::new("/Volumes/Media"), Some(home)),
            Path::new("/Volumes/Media").display().to_string()
        );
        assert_eq!(
            short_path(Path::new("/Users/me/Downloads"), None),
            Path::new("/Users/me/Downloads").display().to_string()
        );
    }
}
