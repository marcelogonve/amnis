//! Drives the interface against a stand-in engine and checks what it asks
//! that engine to do.
//!
//! Nothing here needs a window or a graphics card. Every frame also goes
//! through the accessibility check of the test harness, so a control without
//! a name fails these tests.

mod support;

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use amnis::App;
use amnis_core::{Command, Event, Preview, Settings, ThemeChoice, TorrentSource};
use eframe::egui::{self, Key, Modifiers, Role, accesskit::Toggled};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use support::{
    FakeAssociations, FakeBackend, WINDOW_SIZE, Window, file, harness, harness_for,
    sample_snapshot, settings,
};

const MAGNET: &str = "magnet:?xt=urn:btih:cab507494d02ebb1178b38f2e9d7be299c86b862";
const OTHER_MAGNET: &str = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10";

/// The switch that has the system open torrents with Amnis.
const OPENS_TORRENTS: &str = "Open torrent files and magnet links with Amnis";

const DEBIAN: &str = "debian-13.8.0-amd64-netinst.iso";
const FILMS: &str = "Public Domain Film Collection";
const UBUNTU: &str = "ubuntu-26.04-desktop-amd64.iso";
const ARCH: &str = "archlinux-2026.12.01-x86_64.iso";

/// A window showing the sample list, and the engine behind it.
fn sample_window() -> (std::sync::Arc<FakeBackend>, Harness<'static, Window>) {
    let backend = FakeBackend::showing(sample_snapshot());
    let mut window = harness(backend.clone(), ThemeChoice::Light);
    window.run();
    (backend, window)
}

fn shows_row(window: &Harness<'_, Window>, name: &str) -> bool {
    window
        .query_by_role_and_label(Role::ListItem, name)
        .is_some()
}

fn type_text(window: &mut Harness<'_, Window>, text: &str) {
    window.event(egui::Event::Text(text.to_owned()));
    window.run();
}

/// A file as the system hands it over when it is dropped on the window.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("not readable in tests".to_owned())
    }
}

#[test]
fn a_row_button_pauses_or_resumes_its_torrent() {
    let (backend, mut window) = sample_window();

    window
        .get_all_by_label("Pause")
        .next()
        .expect("a pause button")
        .click();
    window.run();
    assert!(matches!(
        backend.take_commands().as_slice(),
        [Command::Pause(6)]
    ));

    window
        .get_all_by_label("Resume")
        .next()
        .expect("a resume button")
        .click();
    window.run();
    assert!(matches!(
        backend.take_commands().as_slice(),
        [Command::Resume(3)]
    ));
}

#[test]
fn selecting_a_row_opens_its_details() {
    let (backend, mut window) = sample_window();
    assert!(window.query_by_label("Close details").is_none());

    window.get_by_role_and_label(Role::ListItem, FILMS).click();
    window.run();
    assert_eq!(window.state().0.selected(), Some(5));
    assert!(window.query_by_label("6 FILES").is_some());

    // Deselecting a file asks the engine for the remaining ones.
    window.get_by_label("His Girl Friday (1940).mkv").click();
    window.run();
    assert!(matches!(
        backend.take_commands().as_slice(),
        [Command::SetFiles { id: 5, files }] if files == &[0, 3, 4, 5]
    ));

    window.get_by_label("Close details").click();
    window.run();
    assert_eq!(window.state().0.selected(), None);
}

#[test]
fn filters_and_search_narrow_the_list() {
    let (_backend, mut window) = sample_window();

    window
        .get_by_role_and_label(Role::RadioButton, "Paused")
        .click();
    window.run();
    assert!(shows_row(&window, ARCH));
    assert!(!shows_row(&window, DEBIAN));

    window
        .get_by_role_and_label(Role::RadioButton, "All")
        .click();
    window.run();
    window.key_press_modifiers(Modifiers::COMMAND, Key::F);
    window.run();
    type_text(&mut window, "UBUNTU");
    assert!(shows_row(&window, UBUNTU));
    assert!(!shows_row(&window, DEBIAN));

    type_text(&mut window, " nothing like this");
    assert!(window.query_by_label("Nothing here").is_some());
}

#[test]
fn the_keyboard_moves_through_the_list() {
    let (backend, mut window) = sample_window();

    window.key_press(Key::ArrowDown);
    window.run();
    assert_eq!(window.state().0.selected(), Some(6));
    window.key_press(Key::ArrowDown);
    window.run();
    assert_eq!(window.state().0.selected(), Some(5));

    window.key_press(Key::Space);
    window.run();
    assert!(matches!(
        backend.take_commands().as_slice(),
        [Command::Pause(5)]
    ));

    window.key_press(Key::Escape);
    window.run();
    assert_eq!(window.state().0.selected(), None);
}

#[test]
fn a_link_becomes_a_download_of_the_chosen_files() {
    let (backend, mut window) = sample_window();

    window.key_press_modifiers(Modifiers::COMMAND, Key::N);
    window.run();
    type_text(&mut window, MAGNET);
    window.get_by_label("Continue").click();
    // The dialog now shows a spinner, which never stops asking for frames.
    window.run_ok();
    assert!(matches!(
        backend.take_commands().as_slice(),
        [Command::Inspect { request: 1, source: TorrentSource::Magnet(link) }] if link == MAGNET
    ));

    backend.emit(Event::Inspected(Box::new(Preview::fake(
        1,
        "Open Movies",
        vec![
            file("Spring (2019).mkv", 640_000_000),
            file("Charge (2022).mkv", 388_000_000),
            file("credits.txt", 4_200),
        ],
    ))));
    window.run();
    assert!(window.query_by_label("Open Movies").is_some());

    window.get_by_label("Charge (2022).mkv").click();
    window.run();
    window.get_by_label("Download").click();
    window.run();

    let commands = backend.take_commands();
    let [Command::Add(request)] = commands.as_slice() else {
        panic!("expected a single add command, got {commands:?}");
    };
    assert_eq!(request.only_files, Some(vec![0, 2]));
    assert_eq!(
        request.output_dir,
        PathBuf::from("/home/ada/Downloads/Open Movies")
    );
    assert!(!request.paused);
    assert!(window.query_by_label("Download").is_none());
}

#[test]
fn text_that_is_not_a_link_is_rejected_without_asking_the_engine() {
    let (backend, mut window) = sample_window();

    window.key_press_modifiers(Modifiers::COMMAND, Key::N);
    window.run();
    type_text(&mut window, "just some words");
    window.get_by_label("Continue").click();
    window.run();

    assert!(
        window
            .query_by_label_contains("That is not a magnet link")
            .is_some()
    );
    assert!(backend.take_commands().is_empty());
}

#[test]
fn pasting_or_dropping_starts_adding_right_away() {
    let (backend, mut window) = sample_window();

    window.event(egui::Event::Paste(format!("look at this: {MAGNET}")));
    window.run_ok();
    assert!(matches!(
        backend.take_commands().as_slice(),
        [Command::Inspect { request: 1, source: TorrentSource::Magnet(link) }] if link == MAGNET
    ));

    // A second source waits until the first one is dealt with.
    let dropped = PathBuf::from("/home/ada/Downloads/debian.torrent");
    window
        .input_mut()
        .dropped_files
        .push(std::sync::Arc::new(Dropped(dropped.clone())));
    window.run_ok();
    assert!(backend.take_commands().is_empty());

    window.get_by_label("Cancel").click();
    window.run_ok();
    assert!(matches!(
        backend.take_commands().as_slice(),
        [
            Command::CancelInspect { request: 1 },
            Command::Inspect { request: 2, source: TorrentSource::File(path) },
        ] if path == &dropped
    ));
}

#[test]
fn a_source_that_cannot_be_read_is_explained() {
    let (backend, mut window) = sample_window();

    window
        .state_mut()
        .0
        .open_source(TorrentSource::Magnet(OTHER_MAGNET.to_owned()));
    window.run_ok();
    backend.emit(Event::InspectFailed {
        request: 1,
        error: "no peers answered in time\nwith a second line of detail".to_owned(),
    });
    window.run();

    assert!(window.query_by_label("Could not add torrent").is_some());
    assert!(window.query_by_label("no peers answered in time").is_some());

    window.get_by_label("Close").click();
    window.run();
    assert!(window.query_by_label("Could not add torrent").is_none());
}

#[test]
fn removing_asks_first_and_can_delete_the_files() {
    let (backend, mut window) = sample_window();

    window.get_by_role_and_label(Role::ListItem, ARCH).click();
    window.run();
    window.key_press(Key::Delete);
    window.run();
    assert!(window.query_by_label("Remove torrent?").is_some());
    assert!(backend.take_commands().is_empty());

    window
        .get_by_label("Also delete the downloaded files")
        .click();
    window.run();
    window.get_by_label("Remove").click();
    window.run();

    assert!(matches!(
        backend.take_commands().as_slice(),
        [Command::Remove {
            id: 3,
            delete_files: true
        }]
    ));
    assert_eq!(window.state().0.selected(), None);
}

#[test]
fn settings_take_effect_as_they_change_and_are_saved() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let settings_file = folder.path().join("settings.json");
    let backend = FakeBackend::showing(sample_snapshot());
    let app = App::new(
        backend.clone(),
        settings(ThemeChoice::Light),
        Some(settings_file.clone()),
    );
    let mut window = harness_for(app, WINDOW_SIZE);
    window.run();

    window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    window.run();
    window
        .get_by_role_and_label(Role::Switch, "Keep seeding when a download completes")
        .click();
    window.run();
    assert!(matches!(
        backend.take_commands().as_slice(),
        [Command::SetSeedAfterCompletion(false)]
    ));

    window.get_by_label("Download limit").click();
    window.run();
    type_text(&mut window, "500");
    assert!(matches!(
        backend.take_commands().as_slice(),
        [Command::SetLimits {
            download: Some(500_000),
            upload: None
        }]
    ));

    window
        .get_by_role_and_label(Role::RadioButton, "Dark")
        .click();
    window.run();
    assert_eq!(window.ctx.theme(), egui::Theme::Dark);

    window.get_by_label("Done").click();
    window.run();
    assert!(window.query_by_label("Done").is_none());

    let saved = Settings::load(&settings_file);
    assert_eq!(&saved, window.state().0.settings());
    assert!(!saved.seed_after_completion);
    assert_eq!(saved.download_limit_kbps, Some(500));
    assert_eq!(saved.theme, ThemeChoice::Dark);
}

/// The settings of an Amnis on a system that has to be told what Amnis
/// opens, and what that system has been told.
fn settings_with_the_switch(refuses: bool) -> (Arc<AtomicBool>, Harness<'static, Window>) {
    let (told, associations) = FakeAssociations::new(refuses);
    let app = App::new(
        FakeBackend::showing(sample_snapshot()),
        settings(ThemeChoice::Light),
        None,
    )
    .with_associations(associations);
    let mut window = harness_for(app, WINDOW_SIZE);
    window.run();
    window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    window.run();
    (told, window)
}

fn switch_is_on(window: &Harness<'_, Window>) -> bool {
    let switch = window.get_by_role_and_label(Role::Switch, OPENS_TORRENTS);
    switch.accesskit_node().toggled() == Some(Toggled::True)
}

#[test]
fn the_system_is_told_to_open_torrents_with_amnis_from_the_settings() {
    let (told, mut window) = settings_with_the_switch(false);
    assert!(!switch_is_on(&window));
    assert!(window.query_by_label_contains("Default apps").is_some());

    window
        .get_by_role_and_label(Role::Switch, OPENS_TORRENTS)
        .click();
    window.run();
    assert!(told.load(Ordering::Relaxed));
    assert!(switch_is_on(&window));

    window
        .get_by_role_and_label(Role::Switch, OPENS_TORRENTS)
        .click();
    window.run();
    assert!(!told.load(Ordering::Relaxed));
    assert!(!switch_is_on(&window));
}

#[test]
fn the_switch_starts_where_the_system_says_it_is() {
    let (told, associations) = FakeAssociations::new(false);
    told.store(true, Ordering::Relaxed);
    let app = App::new(
        FakeBackend::showing(sample_snapshot()),
        settings(ThemeChoice::Light),
        None,
    )
    .with_associations(associations);
    let mut window = harness_for(app, WINDOW_SIZE);
    window.run();
    window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    window.run();

    assert!(switch_is_on(&window));
}

#[test]
fn a_system_that_cannot_be_told_is_reported_and_the_switch_stays_off() {
    let (told, mut window) = settings_with_the_switch(true);

    window
        .get_by_role_and_label(Role::Switch, OPENS_TORRENTS)
        .click();
    window.run();

    assert!(!told.load(Ordering::Relaxed));
    assert!(!switch_is_on(&window));
    assert!(
        window
            .query_by_label("Could not change which application opens torrents: access is denied")
            .is_some()
    );
}

#[test]
fn the_switch_is_not_offered_where_the_system_needs_no_telling() {
    let (_backend, mut window) = sample_window();
    window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    window.run();

    assert!(window.query_by_label("Done").is_some());
    assert!(
        window
            .query_by_role_and_label(Role::Switch, OPENS_TORRENTS)
            .is_none()
    );
}

#[test]
fn what_the_engine_reports_reaches_the_user() {
    let (backend, mut window) = sample_window();

    backend.emit(Event::Completed {
        id: 6,
        name: DEBIAN.to_owned(),
    });
    backend.emit(Event::Error {
        action: "pause the torrent".to_owned(),
        message: "the disk is full".to_owned(),
    });
    window.run();

    assert!(
        window
            .query_by_label(&format!("{DEBIAN} finished downloading"))
            .is_some()
    );
    assert!(
        window
            .query_by_label("Could not pause the torrent: the disk is full")
            .is_some()
    );
}

#[test]
fn the_settings_are_in_their_place_as_soon_as_they_open() {
    // From the smallest window, in which the settings scroll, to ones in
    // which they fit with room to spare.
    for height in (400..=800).step_by(10).map(|height| height as f32) {
        for with_switch in [false, true] {
            let mut app = App::new(
                FakeBackend::showing(sample_snapshot()),
                settings(ThemeChoice::Light),
                None,
            );
            if with_switch {
                app = app.with_associations(FakeAssociations::new(false).1);
            }
            let mut window = harness_for(app, egui::vec2(960.0, height));
            window.run();
            window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
            window.run();

            // Nothing asks for another frame here. Drawn again all the
            // same, as it is when the pointer moves, nothing may move.
            let place = |window: &Harness<'_, Window>| {
                (
                    window.get_by_label("Close settings").rect(),
                    window.get_by_label("Done").rect(),
                )
            };
            let opened = place(&window);
            window.run_steps(3);
            assert_eq!(
                place(&window),
                opened,
                "in a window {height} points high, switch: {with_switch}"
            );
            assert!(opened.1.bottom() <= height, "the footer is cut off");
        }
    }
}

#[test]
fn every_dialog_fits_the_smallest_window() {
    let backend = FakeBackend::showing(sample_snapshot());
    // With every setting there is, which is one more on some systems.
    let (_told, associations) = FakeAssociations::new(false);
    let app = App::new(backend.clone(), settings(ThemeChoice::Dark), None)
        .with_associations(associations);
    let mut window = harness_for(app, egui::vec2(640.0, 400.0));
    window.run();

    window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    window.run();
    let done = window.get_by_label("Done").rect();
    assert!(done.bottom() <= 400.0, "the settings footer is cut off");
    window.get_by_label("Done").click();
    window.run();

    window
        .state_mut()
        .0
        .open_source(TorrentSource::Magnet(MAGNET.to_owned()));
    let files = (0..40)
        .map(|index| file(&format!("Episode {index:02}.mkv"), 700_000_000))
        .collect();
    backend.emit(Event::Inspected(Box::new(Preview::fake(
        1, "A Series", files,
    ))));
    window.run();
    let download = window.get_by_label("Download").rect();
    assert!(download.bottom() <= 400.0, "the add footer is cut off");
}
