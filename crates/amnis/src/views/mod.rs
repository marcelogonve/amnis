//! The screens and dialogs that make up the window.

pub mod add;
pub mod inspector;
pub mod list;
pub mod remove;
pub mod settings;

use eframe::egui::{Context, Frame, Id, Margin, Modal, Ui};

use crate::theme;

/// Shows a dialog over the rest of the window.
///
/// Returns what the contents returned and whether the user dismissed the
/// dialog by pressing Escape or clicking outside it.
pub fn dialog<R>(
    ctx: &Context,
    id: &str,
    width: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> (R, bool) {
    let frame = Frame::window(&ctx.global_style()).inner_margin(Margin::same(20));
    let response = Modal::new(Id::unique(id)).frame(frame).show(ctx, |ui| {
        ui.set_width(width);
        add_contents(ui)
    });
    let dismissed = response.should_close();
    (response.inner, dismissed)
}

/// The heading at the top of a dialog.
pub fn dialog_title(ui: &mut Ui, text: &str) {
    ui.label(theme::semibold(text).size(16.0));
}
