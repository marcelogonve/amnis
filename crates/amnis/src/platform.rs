//! The few things that differ between operating systems.

#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::process::Command;
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

use amnis_core::TorrentSource;
use anyhow::Context as _;
use eframe::egui::{Context, ViewportBuilder};

use crate::associations::Associations;

/// Whether the toolbar is drawn inside the window's title bar.
pub const INTEGRATED_TITLE_BAR: bool = cfg!(target_os = "macos");

/// Width kept free for the window buttons when the title bar is integrated.
///
/// macOS draws its three buttons up to 69 points from the left edge.
pub const WINDOW_BUTTONS_WIDTH: f32 = 80.0;

/// Height of the toolbar when it is drawn inside the title bar.
///
/// macOS centres its window buttons 16 points below the top edge and they
/// cannot be moved without native code, so the bar is kept low enough for
/// its controls to sit on nearly the same line.
pub const INTEGRATED_TOOLBAR_HEIGHT: f32 = 38.0;

/// Whether closing the window leaves the application running.
///
/// On macOS an application outlives its windows: the red button puts the
/// window away and the Dock icon brings it back. Elsewhere nothing would
/// lead back to a hidden window, so closing it quits.
pub const STAYS_OPEN_WITHOUT_WINDOW: bool = cfg!(target_os = "macos");

/// Whether the window has to be drawn again for a moment after it changes
/// size.
///
/// On macOS a frame drawn at the end of a resize is handed to the system
/// together with the resize itself, and only reaches the screen when the
/// application next has something to do. Left alone, an idle window shows
/// its old contents stretched to the new size until then.
pub const REPAINTS_AFTER_RESIZE: bool = cfg!(target_os = "macos");

/// Whether a window that cannot come to the front asks for attention.
///
/// macOS and Windows bring a window to the front when it asks. On Wayland a
/// window cannot do that by itself, and on X11 the window manager may refuse.
/// The window then asks for attention, and the desktop decides how to show
/// it: a notice that the window is ready, or its entry in the task bar
/// lighting up.
pub const ASKS_FOR_ATTENTION: bool = cfg!(not(any(target_os = "macos", target_os = "windows")));

/// How the action that shows a download in the file manager is called.
pub const REVEAL_LABEL: &str = if cfg!(target_os = "macos") {
    "Show in Finder"
} else if cfg!(target_os = "windows") {
    "Show in Explorer"
} else {
    "Show in folder"
};

/// The window the application starts with.
pub fn viewport() -> ViewportBuilder {
    let mut viewport = ViewportBuilder::default()
        .with_title("Amnis")
        .with_app_id("amnis")
        .with_inner_size([960.0, 640.0])
        .with_min_inner_size([640.0, 400.0])
        .with_drag_and_drop(true);
    // The icon is part of the program, so a failure to decode it would be a
    // defect caught in development. The window is still usable without it.
    match eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/icon-256.png")) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(error) => tracing::warn!("the window icon could not be decoded: {error}"),
    }
    if INTEGRATED_TITLE_BAR {
        viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
    } else {
        viewport
    }
}

/// Has `deliver` called with the torrents the system asks Amnis to open
/// other than through its command line. Call it on the main thread before the
/// window exists.
///
/// On macOS a file opened from Finder, or a link clicked in a browser, does
/// not start the application with an argument: it reaches the application
/// that is running, or that was just started for it, as an event. `deliver`
/// is then called on the main thread, possibly before there is a window.
/// Windows and Linux start the program again with an argument instead, so
/// there this does nothing.
pub fn deliver_opened_torrents(deliver: impl Fn(Vec<TorrentSource>) + 'static) {
    #[cfg(target_os = "macos")]
    amnis_macos::deliver_opened_items(move |opened| {
        let sources = torrents_among(opened);
        if !sources.is_empty() {
            deliver(sources);
        }
    });
    #[cfg(not(target_os = "macos"))]
    drop(deliver);
}

/// Picks out what names a torrent. Anything can be dropped on the icon of
/// an application, and any link can be sent to it.
#[cfg(target_os = "macos")]
fn torrents_among(opened: Vec<amnis_macos::Opened>) -> Vec<TorrentSource> {
    opened
        .into_iter()
        .filter_map(|item| match item {
            amnis_macos::Opened::File(path) => TorrentSource::from_path(&path),
            amnis_macos::Opened::Link(link) => match TorrentSource::parse(&link)? {
                source @ TorrentSource::Magnet(_) => Some(source),
                // Addresses and files are not what a link to Amnis is for.
                _ => None,
            },
        })
        .collect()
}

/// The way to have the system open torrent files and magnet links with
/// Amnis, where Amnis arranges that itself and offers it in its settings.
///
/// That is Windows, where the registry is written to. macOS reads what Amnis
/// opens from its bundle, and a Linux desktop from the menu entry that the
/// package installs, so there is nothing to offer on either.
pub fn associations() -> Option<Box<dyn Associations>> {
    #[cfg(windows)]
    {
        use crate::associations::{RegisteredHandler, UserRegistry};

        let executable = std::env::current_exe().ok()?;
        let mut handler = RegisteredHandler::new(UserRegistry::software(), &executable)?;
        // Amnis is unpacked, not installed, so it may have been started from
        // another place than the one that was registered.
        match handler.follow_executable() {
            Ok(true) => tracing::info!("Windows now opens torrents with this Amnis"),
            Ok(false) => {}
            Err(error) => tracing::warn!("the registry could not be updated: {error:#}"),
        }
        Some(Box::new(handler))
    }
    #[cfg(not(windows))]
    None
}

/// Gets the application ready to run without its window. Call it once the
/// window exists.
pub fn prepare_to_run_without_window() {
    #[cfg(target_os = "macos")]
    {
        amnis_macos::show_window_on_reopen();
        amnis_macos::keep_working_while_hidden();
    }
}

/// Takes the window off the screen without waiting for the next frame.
///
/// Only macOS needs it, where quitting from the menu or the Dock does not go
/// through the window. Elsewhere the frame that closes the window hides it.
pub fn hide_window_now() {
    #[cfg(target_os = "macos")]
    amnis_macos::hide_windows();
}

/// Maximizes the window, or puts it back to the size it had before.
pub fn toggle_maximized(ctx: &Context) {
    // macOS animates the change and redraws the window along the way, but
    // only when it is asked outside the handling of an event.
    #[cfg(target_os = "macos")]
    {
        let _ = ctx;
        amnis_macos::zoom_main_window();
    }
    #[cfg(not(target_os = "macos"))]
    {
        use eframe::egui::ViewportCommand;

        let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
}

/// Tells the user that Amnis is already running but did not take what this
/// one was asked to open. Nothing else would show that anything happened.
pub fn report_unresponsive_instance() {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("Amnis is already running")
        .set_description(
            "Amnis is already running, but it does not respond. Quit it and try again.",
        )
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

/// The home folder of the current user.
pub fn home_dir() -> Option<PathBuf> {
    static HOME: OnceLock<Option<PathBuf>> = OnceLock::new();
    HOME.get_or_init(std::env::home_dir).clone()
}

/// Shows `path` in the system file manager, selecting it where possible.
///
/// A download that has not written anything yet has no file to show, so the
/// closest folder that exists is opened instead.
pub fn reveal(path: &Path) -> anyhow::Result<()> {
    if path.exists() {
        return reveal_existing(path);
    }
    let folder = path
        .ancestors()
        .skip(1)
        .find(|ancestor| ancestor.is_dir())
        .with_context(|| format!("{} does not exist yet", path.display()))?;
    open::that_detached(folder).with_context(|| format!("could not open {}", folder.display()))
}

#[cfg(target_os = "macos")]
fn reveal_existing(path: &Path) -> anyhow::Result<()> {
    Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn()
        .map(drop)
        .context("could not open Finder")
}

#[cfg(target_os = "windows")]
fn reveal_existing(path: &Path) -> anyhow::Result<()> {
    Command::new("explorer")
        .arg("/select,")
        .arg(path)
        .spawn()
        .map(drop)
        .context("could not open Explorer")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn reveal_existing(path: &Path) -> anyhow::Result<()> {
    // There is no portable way to select a file, so its folder is opened.
    let folder = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    open::that_detached(folder).with_context(|| format!("could not open {}", folder.display()))
}

/// Asks the user for one or more `.torrent` files.
pub fn pick_torrent_files() -> Vec<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Add torrent")
        .add_filter("Torrent files", &["torrent"])
        .pick_files()
        .unwrap_or_default()
}

/// Asks the user for a folder, starting the dialog at `start`.
pub fn pick_folder(start: &Path) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Choose a folder")
        .set_directory(start)
        .pick_folder()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use amnis_macos::Opened;

    use super::*;

    const MAGNET: &str = "magnet:?xt=urn:btih:cab507494d02ebb1178b38f2e9d7be299c86b862";

    #[test]
    fn torrent_files_and_magnet_links_are_taken_from_what_the_system_opens() {
        let opened = vec![
            Opened::File(PathBuf::from("/Users/me/Downloads/debian 13.torrent")),
            Opened::Link(MAGNET.to_owned()),
        ];
        assert_eq!(
            torrents_among(opened),
            [
                TorrentSource::File(PathBuf::from("/Users/me/Downloads/debian 13.torrent")),
                TorrentSource::Magnet(MAGNET.to_owned()),
            ]
        );
    }

    #[test]
    fn whatever_else_the_system_opens_is_left_out() {
        let opened = vec![
            Opened::File(PathBuf::from("/Users/me/Documents/notes.txt")),
            Opened::Link("https://example.org/debian.torrent".to_owned()),
            Opened::Link("/Users/me/Downloads/debian.torrent".to_owned()),
            Opened::Link("mailto:someone@example.org".to_owned()),
        ];
        assert_eq!(torrents_among(opened), []);
    }
}
