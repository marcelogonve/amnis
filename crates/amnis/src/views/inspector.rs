//! The side panel with the details of the selected torrent.

use amnis_core::{TorrentSnapshot, TorrentStatus, format, model::fraction};
use eframe::egui::{
    Align, Label, Layout, Rect, RichText, ScrollArea, Sense, TextWrapMode, Ui, Vec2, pos2, vec2,
};
use egui_phosphor::regular as icon;

use crate::{
    app::Action,
    platform,
    presentation::{self, Tone},
    theme::{self, Palette},
    widgets,
};

/// Width of the panel.
pub const WIDTH: f32 = 320.0;

const FILE_ROW: f32 = 40.0;
const DETAIL_ROW: f32 = 20.0;
const LABEL_WIDTH: f32 = 78.0;

pub fn show(ui: &mut Ui, torrent: &TorrentSnapshot, actions: &mut Vec<Action>) {
    let palette = Palette::of(ui);
    let tone = Tone::of(torrent);

    ui.horizontal_top(|ui| {
        // The name wraps, so the close button is placed first, on the right.
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if widgets::icon_button(ui, icon::X, "Close details").clicked() {
                actions.push(Action::Select(None));
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.add_space(4.0);
                ui.add(
                    Label::new(theme::semibold(&torrent.info.name).size(14.5))
                        .wrap_mode(TextWrapMode::Wrap),
                );
            });
        });
    });

    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
        ui.painter()
            .circle_filled(dot.center(), 3.5, tone.color(&palette));
        ui.label(RichText::new(presentation::status_label(torrent)).color(palette.text_muted));
    });

    ui.add_space(8.0);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    widgets::progress_bar(ui, bar, torrent.fraction(), tone.color(&palette));
    ui.add_space(2.0);
    widgets::muted(
        ui,
        format!(
            "{} of {} · {}",
            format::bytes(torrent.progress_bytes),
            format::bytes(torrent.total_bytes),
            format::percent(torrent.fraction())
        ),
    );

    if let Some(error) = &torrent.error {
        ui.add_space(4.0);
        ui.add(
            Label::new(RichText::new(presentation::first_line(error)).color(palette.danger))
                .wrap_mode(TextWrapMode::Wrap),
        );
    }

    ui.add_space(10.0);
    actions_row(ui, torrent, actions);
    ui.add_space(10.0);
    widgets::hairline(ui);

    // Everything below scrolls, so that a short window or a long list of
    // files never pushes the controls above out of reach.
    ui.spacing_mut().item_spacing.y = 0.0;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(14.0);
        details(ui, torrent, actions);
        ui.add_space(16.0);
        files(ui, torrent, actions);
        ui.add_space(8.0);
    });
}

fn details(ui: &mut Ui, torrent: &TorrentSnapshot, actions: &mut Vec<Action>) {
    let running = matches!(
        torrent.status,
        TorrentStatus::Downloading | TorrentStatus::Seeding
    );
    if running {
        detail(ui, "Download", &format::speed(torrent.download_speed));
        detail(ui, "Upload", &format::speed(torrent.upload_speed));
        if let Some(eta) = torrent.eta {
            detail(ui, "Time left", &format::duration(eta));
        }
        detail(
            ui,
            "Peers",
            &format!(
                "{} connected · {} known",
                torrent.peers.connected, torrent.peers.seen
            ),
        );
        detail(ui, "Uploaded", &format::bytes(torrent.uploaded_bytes));
    }

    let location =
        presentation::short_path(&torrent.info.output_dir, platform::home_dir().as_deref());
    if detail_link(ui, "Location", &location, platform::REVEAL_LABEL) {
        actions.push(Action::Reveal(torrent.id));
    }
    if detail_link(ui, "Info hash", &torrent.info.info_hash, "Copy info hash") {
        actions.push(Action::CopyText {
            text: torrent.info.info_hash.clone(),
            what: "Info hash",
        });
    }
}

/// One line of the details: a label and its value.
fn detail(ui: &mut Ui, label: &str, value: &str) {
    detail_row(ui, label, |ui| {
        ui.add(Label::new(theme::medium(value)).truncate());
    });
}

/// A detail whose value can be clicked. Returns whether it was.
fn detail_link(ui: &mut Ui, label: &str, value: &str, hint: &str) -> bool {
    let palette = Palette::of(ui);
    let mut clicked = false;
    detail_row(ui, label, |ui| {
        let response = ui
            .add(
                Label::new(theme::medium(value))
                    .truncate()
                    .sense(Sense::click()),
            )
            .on_hover_text(hint);
        if response.hovered() {
            ui.painter().hline(
                response.rect.x_range(),
                response.rect.bottom() - 1.0,
                (1.0, palette.text_faint),
            );
        }
        clicked = response.clicked();
    });
    clicked
}

fn detail_row(ui: &mut Ui, label: &str, value: impl FnOnce(&mut Ui)) {
    let palette = Palette::of(ui);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), DETAIL_ROW),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(
                vec2(LABEL_WIDTH, DETAIL_ROW),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.label(RichText::new(label).color(palette.text_muted));
                    ui.allocate_space(vec2(ui.available_width(), 0.0));
                },
            );
            value(ui);
        },
    );
}

fn actions_row(ui: &mut Ui, torrent: &TorrentSnapshot, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        if torrent.can_pause() {
            if widgets::secondary_button(ui, "Pause").clicked() {
                actions.push(Action::Pause(torrent.id));
            }
        } else if widgets::secondary_button(ui, "Resume").clicked() {
            actions.push(Action::Resume(torrent.id));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if widgets::icon_button(ui, icon::TRASH, "Remove torrent").clicked() {
                actions.push(Action::AskRemove(torrent.id));
            }
            if widgets::icon_button(ui, icon::LINK, "Copy magnet link").clicked() {
                actions.push(Action::CopyMagnet(torrent.id));
            }
            if widgets::icon_button(ui, icon::FOLDER_OPEN, platform::REVEAL_LABEL).clicked() {
                actions.push(Action::Reveal(torrent.id));
            }
        });
    });
}

fn files(ui: &mut Ui, torrent: &TorrentSnapshot, actions: &mut Vec<Action>) {
    let palette = Palette::of(ui);
    let visible: Vec<usize> = torrent
        .info
        .files
        .iter()
        .enumerate()
        .filter(|(_, file)| !file.padding)
        .map(|(index, _)| index)
        .collect();
    widgets::section(ui, &presentation::files(visible.len()));
    ui.add_space(2.0);

    // A choice only exists when there is more than one file, and it cannot
    // be changed while the data on disk is still being verified.
    let selectable = visible.len() > 1;
    let enabled = torrent.status != TorrentStatus::Checking;
    let is_selected = |index: usize| torrent.file_selected.get(index).copied().unwrap_or(true);
    let selected_count = visible.iter().filter(|index| is_selected(**index)).count();

    // Space is taken for every file, but only the rows in view are drawn: a
    // torrent can hold many thousands of them.
    let (area, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), FILE_ROW * visible.len() as f32),
        Sense::hover(),
    );
    let clip = ui.clip_rect();
    let first = ((clip.top() - area.top()) / FILE_ROW).floor().max(0.0) as usize;
    let last =
        (((clip.bottom() - area.top()) / FILE_ROW).ceil().max(0.0) as usize).min(visible.len());

    for row in first..last {
        let index = visible[row];
        let file = &torrent.info.files[index];
        let selected = is_selected(index);
        let have = torrent.file_progress.get(index).copied().unwrap_or(0);
        let top = area.top() + row as f32 * FILE_ROW;

        let mut left = area.left();
        if selectable {
            let square = Rect::from_min_size(pos2(left, top + 4.0), Vec2::splat(widgets::CHECKBOX));
            let id = ui.scope_id().with(("file", index));
            let checkbox = widgets::checkbox_at(ui, square, id, selected, enabled, &file.path);
            // The last selected file stays selected: a torrent with nothing
            // to download would only confuse.
            if checkbox.clicked() && (!selected || selected_count > 1) {
                let files = visible
                    .iter()
                    .copied()
                    .filter(|other| {
                        if *other == index {
                            !selected
                        } else {
                            is_selected(*other)
                        }
                    })
                    .collect();
                actions.push(Action::SetFiles {
                    id: torrent.id,
                    files,
                });
            }
            left += widgets::CHECKBOX + 10.0;
        }

        // Room is left on the right for the scroll bar.
        let width = area.right() - left - 10.0;
        let name_color = if selected {
            palette.text
        } else {
            palette.text_faint
        };
        let name = widgets::galley(ui, RichText::new(&file.path), width);
        ui.painter().galley(pos2(left, top + 4.0), name, name_color);
        let detail = if !selected {
            format!("{} · Skipped", format::bytes(file.length))
        } else if have >= file.length {
            format::bytes(file.length)
        } else {
            format!(
                "{} of {} · {}",
                format::bytes(have),
                format::bytes(file.length),
                format::percent(fraction(have, file.length))
            )
        };
        let detail = widgets::galley(ui, RichText::new(detail).size(11.5), width);
        ui.painter()
            .galley(pos2(left, top + 21.0), detail, palette.text_muted);
    }
}
