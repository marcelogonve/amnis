//! Renders the main screens to image files.
//!
//! These are not assertions about pixels. They exist to look at the design
//! and to produce the images used in the documentation:
//!
//! ```text
//! cargo test -p amnis --test screenshots -- --ignored
//! ```
//!
//! Images are written to `target/screenshots`, or to the folder named by the
//! `AMNIS_SCREENSHOT_DIR` environment variable.

mod support;

use std::path::PathBuf;

use amnis::App;
use amnis_core::{EngineState, Event, Preview, Snapshot, ThemeChoice, TorrentSource};
use eframe::egui::{Key, Modifiers};
use egui_kittest::{Harness, kittest::Queryable as _};
use support::{
    FakeAssociations, FakeBackend, WINDOW_SIZE, Window, file, harness, harness_for,
    harness_with_title_bar, sample_snapshot, settings,
};

fn output_dir() -> PathBuf {
    let dir = std::env::var_os("AMNIS_SCREENSHOT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots")
        });
    std::fs::create_dir_all(&dir).expect("screenshot folder");
    dir
}

fn save(harness: &mut Harness<'_, Window>, name: &str) {
    // The pointer is not part of the design.
    harness.remove_cursor();
    harness.run();
    let image = harness.render().expect("rendered image");
    let path = output_dir().join(format!("{name}.png"));
    image.save(&path).expect("saved image");
    println!("wrote {}", path.display());
}

fn empty() -> Snapshot {
    Snapshot {
        state: EngineState::Running,
        listen_port: Some(42420),
        ..Snapshot::default()
    }
}

#[test]
#[ignore = "renders images for a person to look at"]
fn render_screens() {
    for (theme, suffix) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
        let mut window = harness(FakeBackend::showing(sample_snapshot()), theme);
        window.run();
        save(&mut window, &format!("list-{suffix}"));

        window.get_by_label("Public Domain Film Collection").click();
        window.run();
        save(&mut window, &format!("details-{suffix}"));

        let mut window = harness(FakeBackend::showing(empty()), theme);
        window.run();
        save(&mut window, &format!("empty-{suffix}"));

        window.key_press_modifiers(Modifiers::COMMAND, Key::N);
        window.run();
        save(&mut window, &format!("add-link-{suffix}"));

        let backend = FakeBackend::showing(sample_snapshot());
        let mut window = harness(backend.clone(), theme);
        window.state_mut().0.open_source(TorrentSource::Magnet(
            "magnet:?xt=urn:btih:cab507494d02ebb1178b38f2e9d7be299c86b862".to_owned(),
        ));
        backend.emit(Event::Inspected(Box::new(Preview::fake(
            1,
            "Blender Open Movies",
            vec![
                file("Big Buck Bunny (2008).mkv", 912_000_000),
                file("Sintel (2010).mkv", 1_340_000_000),
                file("Tears of Steel (2012).mkv", 1_710_000_000),
                file("Cosmos Laundromat (2015).mkv", 1_180_000_000),
                file("Spring (2019).mkv", 640_000_000),
                file("Sprite Fright (2021).mkv", 1_420_000_000),
                file("Charge (2022).mkv", 388_000_000),
                file("Wing It! (2023).mkv", 512_000_000),
                file("credits.txt", 4_200),
            ],
        ))));
        window.run();
        save(&mut window, &format!("add-files-{suffix}"));

        let mut window = harness(FakeBackend::showing(sample_snapshot()), theme);
        window.run();
        window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
        window.run();
        save(&mut window, &format!("settings-{suffix}"));

        // The settings on a system that has to be told what Amnis opens.
        let (_told, associations) = FakeAssociations::new(false);
        let app = App::new(
            FakeBackend::showing(sample_snapshot()),
            settings(theme),
            None,
        )
        .with_associations(associations);
        let mut window = harness_for(app, WINDOW_SIZE);
        window.run();
        window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
        window.run();
        save(&mut window, &format!("settings-files-and-links-{suffix}"));

        let app = App::new(
            FakeBackend::showing(sample_snapshot()),
            settings(theme),
            None,
        );
        let mut window = harness_with_title_bar(app, WINDOW_SIZE);
        window.run();
        save(&mut window, &format!("title-bar-{suffix}"));
    }
}
