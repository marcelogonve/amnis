//! The settings dialog.

use amnis_core::{Settings, ThemeChoice};
use eframe::egui::{Align, Context, Label, Layout, RichText, ScrollArea, TextEdit, Ui, vec2};
use egui_phosphor::regular as icon;

use crate::{
    platform, presentation,
    theme::{self, Palette},
    views::{dialog, dialog_title},
    widgets::{self, Segment},
};

const WIDTH: f32 = 440.0;
const ROW_HEIGHT: f32 = 28.0;

/// The label of the switch that has the system open torrents with Amnis.
const OPENS_TORRENTS: &str = "Open torrent files and magnet links with Amnis";

/// Whether the system opens torrent files and magnet links with Amnis.
struct OpensTorrents {
    on: bool,
    /// What the user should know about it.
    note: &'static str,
}

pub struct SettingsDialog {
    /// The settings as edited so far.
    pub draft: Settings,
    /// Shown on the systems where Amnis is the one to tell the system.
    opens_torrents: Option<OpensTorrents>,
    port: String,
    download_limit: String,
    upload_limit: String,
    /// Whether the body did not fit in the window the last time it was shown.
    scrolls: bool,
}

/// What the user did with the dialog this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsOutcome {
    Pending,
    Close,
    /// Let the user choose another default download folder.
    PickFolder,
    /// Have the system open torrents with Amnis, or stop it from doing so.
    OpenTorrents(bool),
}

impl SettingsDialog {
    pub fn new(settings: &Settings) -> Self {
        let limit = |limit: Option<u32>| limit.map(|kbps| kbps.to_string()).unwrap_or_default();
        Self {
            draft: settings.clone(),
            opens_torrents: None,
            port: settings.listen_port.to_string(),
            download_limit: limit(settings.download_limit_kbps),
            upload_limit: limit(settings.upload_limit_kbps),
            scrolls: false,
        }
    }

    /// Adds the switch that has the system open torrents with Amnis, in
    /// the position the system reports, with `note` under it.
    pub fn offering_to_open_torrents(mut self, on: bool, note: &'static str) -> Self {
        self.opens_torrents = Some(OpensTorrents { on, note });
        self
    }

    /// Puts that switch where the system says it is, which is not where the
    /// user put it if the system could not be told.
    pub fn set_opens_torrents(&mut self, on: bool) {
        if let Some(opens) = &mut self.opens_torrents {
            opens.on = on;
        }
    }

    pub fn show(&mut self, ctx: &Context) -> SettingsOutcome {
        let (outcome, dismissed) = dialog(ctx, "settings", WIDTH, |ui| self.contents(ui));
        match outcome {
            SettingsOutcome::Pending if dismissed => SettingsOutcome::Close,
            outcome => outcome,
        }
    }

    fn contents(&mut self, ui: &mut Ui) -> SettingsOutcome {
        let palette = Palette::of(ui);
        let mut outcome = SettingsOutcome::Pending;

        ui.horizontal(|ui| {
            dialog_title(ui, "Settings");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, icon::X, "Close settings").clicked() {
                    outcome = SettingsOutcome::Close;
                }
            });
        });

        ui.add_space(4.0);
        // The body scrolls when the window is too short to show all of it.
        let room = (ui.ctx().content_rect().height() - 150.0).max(120.0);
        let body = ScrollArea::vertical()
            .max_height(room)
            // A dialog offers its contents no more height than it had in the
            // frame before, so a body that may shrink below what it needs
            // grows back a little with every frame.
            .min_scrolled_height(room)
            .auto_shrink([false, true])
            .show(ui, |ui| self.body(ui, &mut outcome));
        // Measured against the room there is, not against the height the
        // body was given: making way for the scroll bar must not be what
        // makes the body too long to fit.
        self.scrolls = body.content_size.y > room + 0.5;

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Amnis {}", env!("CARGO_PKG_VERSION")))
                    .size(11.5)
                    .color(palette.text_faint),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::primary_button(ui, "Done").clicked() {
                    outcome = SettingsOutcome::Close;
                }
            });
        });
        outcome
    }

    fn body(&mut self, ui: &mut Ui, outcome: &mut SettingsOutcome) {
        let palette = Palette::of(ui);
        ui.spacing_mut().item_spacing.y = 2.0;
        if self.scrolls {
            // Keeps the controls clear of the scroll bar.
            ui.set_width(ui.available_width() - 12.0);
        }

        ui.add_space(4.0);
        widgets::section(ui, "Downloads");
        row(ui, "Save to", |ui| {
            if widgets::secondary_button(ui, "Change…").clicked() {
                *outcome = SettingsOutcome::PickFolder;
            }
            let shown =
                presentation::short_path(&self.draft.download_dir, platform::home_dir().as_deref());
            ui.add(Label::new(theme::medium(shown)).truncate())
                .on_hover_text(self.draft.download_dir.display().to_string());
        });
        row(ui, "Keep seeding when a download completes", |ui| {
            widgets::toggle(
                ui,
                &mut self.draft.seed_after_completion,
                "Keep seeding when a download completes",
            );
        });

        if let Some(opens) = &mut self.opens_torrents {
            let was_on = opens.on;
            row(ui, OPENS_TORRENTS, |ui| {
                widgets::toggle(ui, &mut opens.on, OPENS_TORRENTS);
            });
            if opens.on != was_on {
                *outcome = SettingsOutcome::OpenTorrents(opens.on);
            }
            ui.add_space(2.0);
            ui.label(
                RichText::new(opens.note)
                    .size(11.5)
                    .color(palette.text_muted),
            );
        }

        ui.add_space(14.0);
        widgets::section(ui, "Speed limits");
        row(ui, "Download", |ui| {
            number(
                ui,
                &mut self.download_limit,
                "Download limit",
                "Unlimited",
                "KB/s",
            );
        });
        row(ui, "Upload", |ui| {
            number(
                ui,
                &mut self.upload_limit,
                "Upload limit",
                "Unlimited",
                "KB/s",
            );
        });
        self.draft.download_limit_kbps = parse_limit(&self.download_limit);
        self.draft.upload_limit_kbps = parse_limit(&self.upload_limit);

        ui.add_space(14.0);
        widgets::section(ui, "Network");
        row(ui, "Port for incoming connections", |ui| {
            number(ui, &mut self.port, "Port for incoming connections", "", "");
        });
        // An unusable port is ignored until it becomes valid again.
        if let Some(port) = self.port.parse::<u16>().ok().filter(|port| *port > 0) {
            self.draft.listen_port = port;
        }
        for (label, value) in [
            ("Forward the port with UPnP", &mut self.draft.enable_upnp),
            ("Find peers with DHT", &mut self.draft.enable_dht),
            (
                "Find peers on the local network",
                &mut self.draft.enable_local_discovery,
            ),
            (
                "Use uTP connections (experimental)",
                &mut self.draft.enable_utp,
            ),
        ] {
            row(ui, label, |ui| {
                widgets::toggle(ui, value, label);
            });
        }
        ui.add_space(2.0);
        ui.label(
            RichText::new("Network changes take effect the next time Amnis starts.")
                .size(11.5)
                .color(palette.text_muted),
        );

        ui.add_space(14.0);
        widgets::section(ui, "Appearance");
        row(ui, "Theme", |ui| {
            widgets::segmented(
                ui,
                &mut self.draft.theme,
                &[
                    Segment {
                        value: ThemeChoice::System,
                        label: "System",
                        count: None,
                    },
                    Segment {
                        value: ThemeChoice::Light,
                        label: "Light",
                        count: None,
                    },
                    Segment {
                        value: ThemeChoice::Dark,
                        label: "Dark",
                        count: None,
                    },
                ],
            );
        });
        ui.add_space(4.0);
    }
}

/// A setting: its name on the left and its control on the right.
fn row(ui: &mut Ui, label: &str, control: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), ROW_HEIGHT),
        Layout::right_to_left(Align::Center),
        |ui| {
            control(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(label).truncate());
            });
        },
    );
}

/// A short field that only takes digits. `name` describes it to assistive
/// technology, since its visible label is drawn elsewhere in the row.
fn number(ui: &mut Ui, text: &mut String, name: &str, hint: &str, unit: &str) {
    if !unit.is_empty() {
        widgets::muted(ui, unit);
    }
    let field = ui
        .add(
            TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(84.0)
                .char_limit(7)
                .margin(vec2(8.0, 5.0)),
        )
        .accessible_name(name);
    if field.changed() {
        text.retain(|character| character.is_ascii_digit());
    }
}

/// A limit in kilobytes per second, where empty or zero means unlimited.
fn parse_limit(text: &str) -> Option<u32> {
    text.parse::<u32>().ok().filter(|limit| *limit > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_zero_limits_mean_unlimited() {
        assert_eq!(parse_limit(""), None);
        assert_eq!(parse_limit("0"), None);
        assert_eq!(parse_limit("250"), Some(250));
        assert_eq!(parse_limit("fast"), None);
    }

    #[test]
    fn the_dialog_starts_from_the_current_settings() {
        let settings = Settings {
            listen_port: 51413,
            download_limit_kbps: Some(900),
            upload_limit_kbps: None,
            ..Settings::default()
        };
        let dialog = SettingsDialog::new(&settings);
        assert_eq!(dialog.draft, settings);
        assert_eq!(dialog.port, "51413");
        assert_eq!(dialog.download_limit, "900");
        assert_eq!(dialog.upload_limit, "");
    }
}
