//! User preferences and their persistence.

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::paths::default_download_dir;

/// Port Amnis listens on unless configured otherwise.
pub const DEFAULT_LISTEN_PORT: u16 = 42420;

/// Which colour scheme the interface uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// Follow the operating system.
    #[default]
    System,
    Light,
    Dark,
}

/// Everything the user can configure.
///
/// Unknown and missing fields are tolerated so that settings written by one
/// version load in another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folder offered as the destination for new downloads.
    pub download_dir: PathBuf,
    /// Keep sharing a torrent after it completes.
    pub seed_after_completion: bool,
    /// Download limit in kilobytes per second; `None` is unlimited.
    pub download_limit_kbps: Option<u32>,
    /// Upload limit in kilobytes per second; `None` is unlimited.
    pub upload_limit_kbps: Option<u32>,
    /// Port for incoming peer connections.
    pub listen_port: u16,
    /// Ask the router to forward the listen port.
    pub enable_upnp: bool,
    /// Find peers through the distributed hash table.
    pub enable_dht: bool,
    /// Find peers on the local network.
    pub enable_local_discovery: bool,
    /// Accept and make uTP connections in addition to TCP.
    pub enable_utp: bool,
    pub theme: ThemeChoice,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            download_dir: default_download_dir(),
            seed_after_completion: true,
            download_limit_kbps: None,
            upload_limit_kbps: None,
            listen_port: DEFAULT_LISTEN_PORT,
            enable_upnp: true,
            enable_dht: true,
            enable_local_discovery: true,
            enable_utp: false,
            theme: ThemeChoice::System,
        }
    }
}

impl Settings {
    /// Loads the settings, falling back to defaults when the file is missing.
    ///
    /// A file that cannot be parsed is set aside with a `.invalid` suffix
    /// instead of being overwritten, so nothing the user wrote is lost.
    pub fn load(path: &Path) -> Self {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(error) => {
                warn!(path = %path.display(), %error, "could not read settings, using defaults");
                return Self::default();
            }
        };
        match serde_json::from_str(&text) {
            Ok(settings) => settings,
            Err(error) => {
                let aside = path.with_extension("json.invalid");
                warn!(
                    path = %path.display(),
                    %error,
                    "settings are not valid, keeping a copy at {} and using defaults",
                    aside.display()
                );
                if let Err(error) = std::fs::rename(path, &aside) {
                    warn!(%error, "could not set the invalid settings aside");
                }
                Self::default()
            }
        }
    }

    /// Writes the settings, replacing the previous file in one step.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("could not create {}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self).context("could not encode settings")?;
        let staging = path.with_extension("json.tmp");
        std::fs::write(&staging, text)
            .with_context(|| format!("could not write {}", staging.display()))?;
        std::fs::rename(&staging, path)
            .with_context(|| format!("could not replace {}", path.display()))?;
        Ok(())
    }

    /// Download limit in bytes per second.
    pub fn download_limit_bps(&self) -> Option<u32> {
        kbps_to_bps(self.download_limit_kbps)
    }

    /// Upload limit in bytes per second.
    pub fn upload_limit_bps(&self) -> Option<u32> {
        kbps_to_bps(self.upload_limit_kbps)
    }
}

fn kbps_to_bps(limit: Option<u32>) -> Option<u32> {
    limit
        .filter(|kbps| *kbps > 0)
        .map(|kbps| kbps.saturating_mul(1000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_yields_defaults() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(
            Settings::load(&dir.path().join("settings.json")),
            Settings::default()
        );
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("nested").join("settings.json");
        let settings = Settings {
            download_dir: PathBuf::from("/data/torrents"),
            seed_after_completion: false,
            download_limit_kbps: Some(2500),
            upload_limit_kbps: Some(100),
            listen_port: 51413,
            enable_upnp: false,
            enable_dht: false,
            enable_local_discovery: false,
            enable_utp: true,
            theme: ThemeChoice::Dark,
        };
        settings.save(&path).expect("save");
        assert_eq!(Settings::load(&path), settings);
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"listen_port": 6881, "from_the_future": true}"#).expect("write");
        let settings = Settings::load(&path);
        assert_eq!(settings.listen_port, 6881);
        assert_eq!(settings.enable_dht, Settings::default().enable_dht);
    }

    #[test]
    fn an_invalid_file_is_set_aside() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ not json").expect("write");
        assert_eq!(Settings::load(&path), Settings::default());
        assert!(!path.exists());
        assert!(dir.path().join("settings.json.invalid").exists());
    }

    #[test]
    fn limits_convert_to_bytes_per_second() {
        let settings = Settings {
            download_limit_kbps: Some(500),
            upload_limit_kbps: Some(0),
            ..Settings::default()
        };
        assert_eq!(settings.download_limit_bps(), Some(500_000));
        assert_eq!(settings.upload_limit_bps(), None);
    }
}
