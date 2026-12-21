//! The list of torrents that fills the main area.

use amnis_core::{EngineState, Snapshot, TorrentId, TorrentSnapshot};
use eframe::egui::{
    Align, Layout, Rect, RichText, Role, ScrollArea, Sense, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;

use crate::{
    app::Action,
    platform,
    presentation::{self, Filter, Tone},
    theme::{self, GUTTER, Palette},
    widgets::{self, ICON_BUTTON},
};

const ROW_HEIGHT: f32 = 64.0;
/// Gap between the edge of the list and a row's highlight.
const ROW_INSET: f32 = 6.0;

pub fn show(
    ui: &mut Ui,
    snapshot: &Snapshot,
    filter: Filter,
    search: &str,
    selected: Option<TorrentId>,
    actions: &mut Vec<Action>,
) {
    if let EngineState::Failed(error) = &snapshot.state {
        message(
            ui,
            icon::WARNING_CIRCLE,
            "Amnis could not start",
            presentation::first_line(error),
        );
        return;
    }
    if snapshot.torrents.is_empty() {
        if snapshot.state == EngineState::Starting {
            starting(ui);
        } else {
            empty(ui, actions);
        }
        return;
    }

    let visible: Vec<&TorrentSnapshot> = snapshot
        .torrents
        .iter()
        .filter(|torrent| filter.matches(torrent) && presentation::matches_search(torrent, search))
        .collect();
    if visible.is_empty() {
        let detail = if search.trim().is_empty() {
            "No torrents in this view."
        } else {
            "No torrents match your search."
        };
        message(ui, icon::MAGNIFYING_GLASS, "Nothing here", detail);
        return;
    }

    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(ROW_INSET);
        for torrent in visible {
            row(ui, torrent, selected == Some(torrent.id), actions);
        }
        ui.add_space(ROW_INSET);
        // Clicking the empty space under the rows clears the selection.
        let rest = ui.allocate_response(ui.available_size(), Sense::click());
        if rest.clicked() {
            actions.push(Action::Select(None));
        }
    });
}

fn row(ui: &mut Ui, torrent: &TorrentSnapshot, selected: bool, actions: &mut Vec<Action>) {
    let palette = Palette::of(ui);
    let (outer, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &torrent.info.name));

    let highlight = outer.shrink2(vec2(ROW_INSET, 1.0));
    let content = highlight.shrink2(vec2(GUTTER - ROW_INSET, 0.0));
    let button = Rect::from_center_size(
        pos2(content.right() - ICON_BUTTON / 2.0, content.center().y),
        Vec2::splat(ICON_BUTTON),
    );

    if ui.is_rect_visible(outer) {
        if selected {
            ui.painter().rect_filled(highlight, 9.0, palette.selected);
        } else if response.hovered() || response.context_menu_opened() {
            ui.painter().rect_filled(highlight, 9.0, palette.surface);
        }

        let text_right = button.left() - 14.0;
        let width = text_right - content.left();
        let tone = Tone::of(torrent);
        let text = presentation::row_text(torrent);

        let name = widgets::galley(ui, theme::medium(&torrent.info.name).size(13.5), width);
        ui.painter()
            .galley(pos2(content.left(), outer.top() + 10.0), name, palette.text);

        let bar = Rect::from_min_size(pos2(content.left(), outer.top() + 34.0), vec2(width, 4.0));
        widgets::progress_bar(ui, bar, torrent.fraction(), tone.color(&palette));

        let detail_top = outer.top() + 44.0;
        let right = widgets::galley(ui, RichText::new(text.right).size(11.5), width * 0.6);
        let right_width = right.size().x;
        ui.painter().galley(
            pos2(text_right - right_width, detail_top),
            right,
            palette.text_muted,
        );
        let left_color = if tone == Tone::Problem {
            palette.danger
        } else {
            palette.text_muted
        };
        let left = widgets::galley(
            ui,
            RichText::new(text.left).size(11.5),
            width - right_width - 16.0,
        );
        ui.painter()
            .galley(pos2(content.left(), detail_top), left, left_color);
    }

    // Added after the row so that it takes the click instead of the row.
    let button_id = response.id.with("action");
    if torrent.can_pause() {
        if widgets::icon_button_at(ui, button, button_id, icon::PAUSE, "Pause").clicked() {
            actions.push(Action::Pause(torrent.id));
        }
    } else if widgets::icon_button_at(ui, button, button_id, icon::PLAY, "Resume").clicked() {
        actions.push(Action::Resume(torrent.id));
    }

    if response.double_clicked() {
        actions.push(Action::Reveal(torrent.id));
    } else if response.clicked() {
        actions.push(Action::Select(if selected {
            None
        } else {
            Some(torrent.id)
        }));
    }
    response.context_menu(|ui| context_menu(ui, torrent, actions));
}

fn context_menu(ui: &mut Ui, torrent: &TorrentSnapshot, actions: &mut Vec<Action>) {
    ui.set_min_width(190.0);
    let id = torrent.id;
    if torrent.can_pause() {
        if ui.button("Pause").clicked() {
            actions.push(Action::Pause(id));
            ui.close();
        }
    } else if ui.button("Resume").clicked() {
        actions.push(Action::Resume(id));
        ui.close();
    }
    ui.separator();
    if ui.button(platform::REVEAL_LABEL).clicked() {
        actions.push(Action::Reveal(id));
        ui.close();
    }
    if ui.button("Copy magnet link").clicked() {
        actions.push(Action::CopyMagnet(id));
        ui.close();
    }
    ui.separator();
    if ui.button("Remove…").clicked() {
        actions.push(Action::AskRemove(id));
        ui.close();
    }
}

fn empty(ui: &mut Ui, actions: &mut Vec<Action>) {
    let palette = Palette::of(ui);
    centered(ui, 176.0, |ui| {
        ui.label(theme::icon(icon::DOWNLOAD_SIMPLE, 36.0).color(palette.text_faint));
        ui.add_space(10.0);
        ui.label(theme::semibold("No torrents yet").size(15.0));
        ui.add_space(2.0);
        widgets::muted(ui, "Drop a .torrent file here or paste a magnet link.");
        ui.add_space(14.0);
        if widgets::primary_button(ui, "Add torrent").clicked() {
            actions.push(Action::OpenAdd);
        }
    });
}

fn starting(ui: &mut Ui) {
    centered(ui, 60.0, |ui| {
        ui.spinner();
        ui.add_space(8.0);
        widgets::muted(ui, "Starting…");
    });
}

fn message(ui: &mut Ui, glyph: &str, title: &str, detail: &str) {
    let palette = Palette::of(ui);
    centered(ui, 110.0, |ui| {
        ui.label(theme::icon(glyph, 30.0).color(palette.text_faint));
        ui.add_space(8.0);
        ui.label(theme::semibold(title).size(15.0));
        ui.add_space(2.0);
        widgets::muted(ui, detail);
    });
}

/// Centres a block of roughly `height` points in the available space.
fn centered(ui: &mut Ui, height: f32, add_contents: impl FnOnce(&mut Ui)) {
    let space = ((ui.available_height() - height) / 2.0).max(GUTTER);
    ui.with_layout(Layout::top_down(Align::Center), |ui| {
        ui.add_space(space);
        ui.spacing_mut().item_spacing.y = 4.0;
        // Keeps long explanations from touching the edges of a narrow window.
        ui.set_max_width((ui.available_width() - 2.0 * GUTTER).max(0.0));
        add_contents(ui);
    });
}
