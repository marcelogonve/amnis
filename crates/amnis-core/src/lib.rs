//! Engine, settings and domain model for the Amnis BitTorrent client.
//!
//! The crate has no user interface. It wraps the BitTorrent session in an
//! [`Engine`] that runs on its own thread and talks to the outside world
//! through plain data: [`Command`]s go in, [`Event`]s and [`Snapshot`]s come
//! out. Any front end can drive it through the [`Backend`] trait.

pub mod engine;
pub mod format;
pub mod instance;
pub mod model;
pub mod paths;
pub mod settings;
pub mod source;

pub use engine::{Backend, Command, Engine, EngineConfig, Event};
pub use instance::{Claim, Instance};
pub use model::{
    AddRequest, EngineState, FileEntry, PeerCounts, Preview, Snapshot, TorrentId, TorrentInfo,
    TorrentSnapshot, TorrentStatus,
};
pub use paths::Paths;
pub use settings::{Settings, ThemeChoice};
pub use source::TorrentSource;
