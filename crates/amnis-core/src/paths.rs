//! Where Amnis keeps its own files.

use std::path::PathBuf;

use anyhow::Context as _;
use directories::{ProjectDirs, UserDirs};

/// Environment variable that relocates every Amnis file under one folder.
///
/// Useful for portable installs and for running a throwaway instance that
/// leaves the real profile untouched.
pub const HOME_ENV: &str = "AMNIS_HOME";

/// Locations of the configuration and state files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// Settings chosen by the user.
    pub config_dir: PathBuf,
    /// State the application maintains by itself.
    pub data_dir: PathBuf,
}

impl Paths {
    /// Resolves the platform's standard locations, honouring [`HOME_ENV`].
    pub fn resolve() -> anyhow::Result<Self> {
        if let Some(home) = std::env::var_os(HOME_ENV).filter(|value| !value.is_empty()) {
            return Ok(Self::under(PathBuf::from(home)));
        }
        let dirs = ProjectDirs::from("", "", "Amnis")
            .context("could not determine the home directory of the current user")?;
        Ok(Self {
            config_dir: dirs.config_dir().to_path_buf(),
            data_dir: dirs.data_dir().to_path_buf(),
        })
    }

    /// Keeps everything under a single folder.
    pub fn under(root: PathBuf) -> Self {
        Self {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    /// Folder holding the list of torrents and their resume data.
    pub fn session_dir(&self) -> PathBuf {
        self.data_dir.join("session")
    }

    /// File holding the DHT routing table between runs.
    pub fn dht_file(&self) -> PathBuf {
        self.data_dir.join("dht.json")
    }

    /// Creates the folders if they do not exist yet.
    pub fn ensure(&self) -> anyhow::Result<()> {
        for dir in [&self.config_dir, &self.data_dir] {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("could not create {}", dir.display()))?;
        }
        Ok(())
    }
}

/// The folder new downloads go to unless the user picks another one.
pub fn default_download_dir() -> PathBuf {
    let user = UserDirs::new();
    user.as_ref()
        .and_then(|dirs| dirs.download_dir().map(PathBuf::from))
        .or_else(|| user.map(|dirs| dirs.home_dir().join("Downloads")))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_root_keeps_config_and_data_apart() {
        let paths = Paths::under(PathBuf::from("/tmp/amnis"));
        assert_eq!(
            paths.settings_file(),
            PathBuf::from("/tmp/amnis/config/settings.json")
        );
        assert_eq!(
            paths.session_dir(),
            PathBuf::from("/tmp/amnis/data/session")
        );
        assert_eq!(paths.dht_file(), PathBuf::from("/tmp/amnis/data/dht.json"));
    }
}
