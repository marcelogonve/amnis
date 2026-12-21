//! The confirmation shown before a torrent is removed.

use amnis_core::TorrentId;
use eframe::egui::{Align, Context, Label, Layout, RichText, TextWrapMode};

use crate::{
    theme::Palette,
    views::{dialog, dialog_title},
    widgets,
};

const WIDTH: f32 = 380.0;

pub struct RemoveDialog {
    pub id: TorrentId,
    pub name: String,
    /// Also delete what the torrent downloaded.
    pub delete_files: bool,
}

/// What the user did with the dialog this frame.
pub enum RemoveOutcome {
    Pending,
    Cancel,
    Confirm,
}

impl RemoveDialog {
    pub fn new(id: TorrentId, name: String) -> Self {
        Self {
            id,
            name,
            delete_files: false,
        }
    }

    pub fn show(&mut self, ctx: &Context) -> RemoveOutcome {
        let (outcome, dismissed) = dialog(ctx, "remove-torrent", WIDTH, |ui| {
            let palette = Palette::of(ui);
            let mut outcome = RemoveOutcome::Pending;
            dialog_title(ui, "Remove torrent?");
            ui.add_space(4.0);
            ui.add(
                Label::new(RichText::new(&self.name).color(palette.text_muted))
                    .wrap_mode(TextWrapMode::Wrap),
            );
            ui.add_space(12.0);
            widgets::checkbox(
                ui,
                &mut self.delete_files,
                "Also delete the downloaded files",
            );
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::danger_button(ui, "Remove").clicked() {
                    outcome = RemoveOutcome::Confirm;
                }
                if widgets::secondary_button(ui, "Cancel").clicked() {
                    outcome = RemoveOutcome::Cancel;
                }
            });
            outcome
        });
        match outcome {
            RemoveOutcome::Pending if dismissed => RemoveOutcome::Cancel,
            outcome => outcome,
        }
    }
}
