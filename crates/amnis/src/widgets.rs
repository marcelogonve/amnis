//! Small reusable controls drawn in the Amnis style.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Button, Color32, CornerRadius, Galley, Rect, Response, RichText, Role, Sense,
    Stroke, StrokeKind, TextStyle, TextWrapMode, Ui, Vec2, WidgetInfo, WidgetText,
};

use crate::theme::{self, Palette, RADIUS};

/// Side of a square icon button.
pub const ICON_BUTTON: f32 = 28.0;

/// Lays out text on a single line, cutting it with an ellipsis at `width`.
pub fn galley(ui: &Ui, text: RichText, width: f32) -> Arc<Galley> {
    WidgetText::from(text).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        width.max(0.0),
        TextStyle::Body,
    )
}

/// A borderless button showing a single icon.
///
/// `label` names the action for tooltips and assistive technology.
pub fn icon_button(ui: &mut Ui, icon: &str, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(ICON_BUTTON), Sense::click());
    paint_icon_button(ui, rect, &response, icon, label, None);
    response.on_hover_text(label)
}

/// Like [`icon_button`], placed at an exact position without taking part in
/// the layout. `id` must be unique among the widgets of `ui`.
pub fn icon_button_at(ui: &mut Ui, rect: Rect, id: egui::Id, icon: &str, label: &str) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    paint_icon_button(ui, rect, &response, icon, label, None);
    response.on_hover_text(label)
}

/// An icon button filled with the accent colour, for the main action.
pub fn accent_icon_button(ui: &mut Ui, icon: &str, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(ICON_BUTTON), Sense::click());
    let accent = Palette::of(ui).accent;
    paint_icon_button(ui, rect, &response, icon, label, Some(accent));
    response.on_hover_text(label)
}

fn paint_icon_button(
    ui: &Ui,
    rect: Rect,
    response: &Response,
    icon: &str,
    label: &str,
    accent: Option<Color32>,
) {
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let palette = Palette::of(ui);
    let active = response.hovered() || response.has_focus();
    let (fill, color) = match accent {
        Some(accent) if active => (accent.gamma_multiply(0.88), palette.on_accent),
        Some(accent) => (accent, palette.on_accent),
        None if response.is_pointer_button_down_on() => (palette.raised_hover, palette.text),
        None if active => (palette.raised, palette.text),
        None => (Color32::TRANSPARENT, palette.text_muted),
    };
    ui.painter().rect_filled(rect, RADIUS, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        theme::icon_font(16.0),
        color,
    );
}

/// The button for the action a dialog exists to perform.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    let palette = Palette::of(ui);
    filled_button(ui, text, palette.accent, palette.on_accent)
}

/// A button for an action that destroys something.
pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    let palette = Palette::of(ui);
    filled_button(ui, text, palette.danger, palette.on_accent)
}

fn filled_button(ui: &mut Ui, text: &str, fill: Color32, color: Color32) -> Response {
    // A disabled button keeps its shape but loses its colour.
    let (fill, color) = if ui.is_enabled() {
        (fill, color)
    } else {
        let palette = Palette::of(ui);
        (palette.raised, palette.text_faint)
    };
    ui.add(
        Button::new(theme::medium(text).color(color))
            .fill(fill)
            .min_size(Vec2::new(76.0, 30.0)),
    )
}

/// A plain button for secondary actions.
pub fn secondary_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(Button::new(text).min_size(Vec2::new(76.0, 30.0)))
}

/// One choice of a [`segmented`] control.
pub struct Segment<'a, T> {
    pub value: T,
    pub label: &'a str,
    /// A number shown next to the label, for example how many items match.
    pub count: Option<usize>,
}

/// A row of mutually exclusive choices. Returns whether the choice changed.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    segments: &[Segment<'_, T>],
) -> bool {
    const HEIGHT: f32 = 26.0;
    const PADDING: f32 = 10.0;
    const SPACING: f32 = 2.0;
    const COUNT_GAP: f32 = 6.0;

    let palette = Palette::of(ui);
    // Measured first, so the control can claim its exact width and keep its
    // order even inside a right-to-left layout.
    let texts: Vec<_> = segments
        .iter()
        .map(|segment| {
            let label = galley(ui, theme::medium(segment.label).size(12.5), f32::INFINITY);
            let count = segment.count.filter(|count| *count > 0).map(|count| {
                galley(
                    ui,
                    RichText::new(count.to_string()).size(11.5),
                    f32::INFINITY,
                )
            });
            let width = label.size().x
                + count
                    .as_ref()
                    .map_or(0.0, |count| count.size().x + COUNT_GAP)
                + PADDING * 2.0;
            (label, count, width)
        })
        .collect();
    let total: f32 = texts.iter().map(|(_, _, width)| width).sum::<f32>()
        + SPACING * segments.len().saturating_sub(1) as f32;

    let mut changed = false;
    ui.allocate_ui_with_layout(
        Vec2::new(total, HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = SPACING;
            for (segment, (label, count, width)) in segments.iter().zip(texts) {
                let selected = *current == segment.value;
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::click());
                let enabled = ui.is_enabled();
                response.widget_info(|| {
                    WidgetInfo::selected(Role::RadioButton, enabled, selected, segment.label)
                });

                if ui.is_rect_visible(rect) {
                    let active = response.hovered() || response.has_focus();
                    if selected {
                        ui.painter().rect_filled(rect, RADIUS, palette.raised);
                    } else if active {
                        ui.painter()
                            .rect_filled(rect, RADIUS, palette.raised.gamma_multiply(0.6));
                    }
                    let color = if selected || active {
                        palette.text
                    } else {
                        palette.text_muted
                    };
                    let mut x = rect.left() + PADDING;
                    let y = rect.center().y - label.size().y / 2.0;
                    let label_width = label.size().x;
                    ui.painter().galley(egui::pos2(x, y), label, color);
                    x += label_width + COUNT_GAP;
                    if let Some(count) = count {
                        let y = rect.center().y - count.size().y / 2.0;
                        ui.painter()
                            .galley(egui::pos2(x, y), count, palette.text_faint);
                    }
                }
                if response.clicked() && !selected {
                    *current = segment.value;
                    changed = true;
                }
            }
        },
    );
    changed
}

/// An on/off switch. `label` names it for assistive technology.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let size = Vec2::new(34.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let enabled = ui.is_enabled();
    let state = *on;
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, state, label));

    if ui.is_rect_visible(rect) {
        let palette = Palette::of(ui);
        let how_on = ui.ctx().animate_bool(response.id, *on);
        let track = lerp_color(palette.raised_hover, palette.accent, how_on);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), track);
        let travel = rect.width() - rect.height();
        let centre = egui::pos2(
            rect.left() + rect.height() / 2.0 + travel * how_on,
            rect.center().y,
        );
        ui.painter()
            .circle_filled(centre, rect.height() / 2.0 - 2.5, Color32::WHITE);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(12),
                Stroke::new(1.5, palette.accent),
                StrokeKind::Outside,
            );
        }
    }
    response
}

/// Side of the square a checkbox is drawn in.
pub const CHECKBOX: f32 = 16.0;

/// A checkbox followed by its label. Returns the response of the whole row.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    let text = galley(
        ui,
        RichText::new(label),
        ui.available_width() - CHECKBOX - 8.0,
    );
    let size = Vec2::new(
        CHECKBOX + 8.0 + text.size().x,
        CHECKBOX.max(text.size().y) + 6.0,
    );
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    let (enabled, state) = (ui.is_enabled(), *checked);
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, state, label));
    if ui.is_rect_visible(rect) {
        let square = Rect::from_center_size(
            egui::pos2(rect.left() + CHECKBOX / 2.0, rect.center().y),
            Vec2::splat(CHECKBOX),
        );
        paint_checkbox(ui, square, &response, state, enabled);
        let palette = Palette::of(ui);
        let position = egui::pos2(square.right() + 8.0, rect.center().y - text.size().y / 2.0);
        ui.painter().galley(position, text, palette.text);
    }
    response
}

/// A checkbox without a visible label, placed at an exact position without
/// taking part in the layout. The caller reacts to a click on the response.
///
/// `id` must be unique among the widgets of `ui`, and `label` names the
/// checkbox for assistive technology.
pub fn checkbox_at(
    ui: &mut Ui,
    square: Rect,
    id: egui::Id,
    checked: bool,
    enabled: bool,
    label: &str,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(square.expand(4.0), id, sense);
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, label));
    if ui.is_rect_visible(square) {
        paint_checkbox(ui, square, &response, checked, enabled);
    }
    response
}

fn paint_checkbox(ui: &Ui, square: Rect, response: &Response, checked: bool, enabled: bool) {
    let palette = Palette::of(ui);
    let fade = if enabled { 1.0 } else { 0.45 };
    let radius = CornerRadius::same(4);
    if checked {
        ui.painter()
            .rect_filled(square, radius, palette.accent.gamma_multiply(fade));
        ui.painter().text(
            square.center(),
            Align2::CENTER_CENTER,
            egui_phosphor::regular::CHECK,
            theme::icon_font(12.0),
            palette.on_accent,
        );
    } else {
        let border = if enabled && response.hovered() {
            palette.text_muted
        } else {
            palette.text_faint
        };
        ui.painter().rect_stroke(
            square,
            radius,
            Stroke::new(1.5, border.gamma_multiply(fade)),
            StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            square.expand(2.0),
            CornerRadius::same(6),
            Stroke::new(1.5, palette.accent),
            StrokeKind::Outside,
        );
    }
}

/// Paints a rounded progress bar into `rect`.
pub fn progress_bar(ui: &Ui, rect: Rect, fraction: f32, fill: Color32) {
    let palette = Palette::of(ui);
    let radius = rect.height() / 2.0;
    ui.painter().rect_filled(rect, radius, palette.track);
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        // Never narrower than a dot, so that the first percent is visible.
        let width = (rect.width() * fraction).max(rect.height());
        let filled = Rect::from_min_size(rect.min, Vec2::new(width, rect.height()));
        ui.painter().rect_filled(filled, radius, fill);
    }
}

/// A small heading that introduces a group of settings or details.
pub fn section(ui: &mut Ui, text: &str) {
    let palette = Palette::of(ui);
    ui.label(
        theme::semibold(text.to_uppercase())
            .size(10.5)
            .extra_letter_spacing(0.6)
            .color(palette.text_faint),
    );
}

/// Secondary text.
pub fn muted(ui: &mut Ui, text: impl Into<String>) -> Response {
    let palette = Palette::of(ui);
    ui.label(RichText::new(text).color(palette.text_muted))
}

/// A one pixel horizontal line across the available width.
pub fn hairline(ui: &mut Ui) {
    let palette = Palette::of(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, palette.border),
    );
}

fn lerp_color(from: Color32, to: Color32, t: f32) -> Color32 {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgb(
        mix(from.r(), to.r()),
        mix(from.g(), to.g()),
        mix(from.b(), to.b()),
    )
}
