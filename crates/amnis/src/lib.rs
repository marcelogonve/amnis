//! The graphical interface of the Amnis BitTorrent client.
//!
//! The interface is a thin layer over [`amnis_core`]: it draws the latest
//! snapshot published by the engine and turns what the user does into
//! commands. It never touches the network or the disk on its own.

pub mod app;
pub mod associations;
pub mod platform;
pub mod presentation;
pub mod theme;
mod views;
pub mod widgets;
pub mod window;

pub use app::{Action, App};
pub use window::Lifecycle;
