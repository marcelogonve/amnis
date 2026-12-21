//! Colours, typography and the egui style built from them.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText,
    Shadow, Stroke, Style, TextStyle, Theme, Vec2,
};

/// Height of the bar at the top of the window.
pub const TOOLBAR_HEIGHT: f32 = 44.0;
/// Height of the bar at the bottom of the window.
pub const STATUS_HEIGHT: f32 = 28.0;
/// Space between the window edge and its content.
pub const GUTTER: f32 = 16.0;
/// Corner radius shared by buttons, inputs and rows.
pub const RADIUS: f32 = 7.0;

/// The colours of one appearance.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Behind the torrent list.
    pub background: Color32,
    /// Bars, side panels and dialogs.
    pub surface: Color32,
    /// Controls at rest and hovered rows.
    pub raised: Color32,
    /// Controls under the pointer.
    pub raised_hover: Color32,
    /// The selected row.
    pub selected: Color32,
    /// Hairlines between regions.
    pub border: Color32,
    pub text: Color32,
    /// Secondary information.
    pub text_muted: Color32,
    /// Hints and disabled content.
    pub text_faint: Color32,
    pub accent: Color32,
    /// Text drawn on top of [`Self::accent`].
    pub on_accent: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    /// The empty part of a progress bar.
    pub track: Color32,
}

impl Palette {
    pub const LIGHT: Self = Self {
        background: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        surface: Color32::from_rgb(0xF7, 0xF7, 0xF8),
        raised: Color32::from_rgb(0xEF, 0xEF, 0xF1),
        raised_hover: Color32::from_rgb(0xE4, 0xE4, 0xE8),
        selected: Color32::from_rgb(0xE6, 0xEE, 0xFD),
        border: Color32::from_rgb(0xE4, 0xE4, 0xE7),
        text: Color32::from_rgb(0x18, 0x18, 0x1B),
        text_muted: Color32::from_rgb(0x6B, 0x6B, 0x74),
        text_faint: Color32::from_rgb(0xA1, 0xA1, 0xAA),
        accent: Color32::from_rgb(0x2F, 0x6F, 0xED),
        on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        success: Color32::from_rgb(0x1E, 0x9E, 0x57),
        warning: Color32::from_rgb(0xD0, 0x7A, 0x0B),
        danger: Color32::from_rgb(0xD9, 0x32, 0x32),
        track: Color32::from_rgb(0xE8, 0xE8, 0xEC),
    };

    pub const DARK: Self = Self {
        background: Color32::from_rgb(0x14, 0x14, 0x17),
        surface: Color32::from_rgb(0x1A, 0x1A, 0x1E),
        raised: Color32::from_rgb(0x25, 0x25, 0x2A),
        raised_hover: Color32::from_rgb(0x30, 0x30, 0x36),
        selected: Color32::from_rgb(0x1E, 0x2B, 0x47),
        border: Color32::from_rgb(0x29, 0x29, 0x2E),
        text: Color32::from_rgb(0xF2, 0xF2, 0xF3),
        text_muted: Color32::from_rgb(0xA0, 0xA0, 0xAB),
        text_faint: Color32::from_rgb(0x66, 0x66, 0x70),
        accent: Color32::from_rgb(0x5B, 0x8D, 0xEF),
        on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        success: Color32::from_rgb(0x3D, 0xC4, 0x7E),
        warning: Color32::from_rgb(0xF0, 0xA0, 0x30),
        danger: Color32::from_rgb(0xF0, 0x6A, 0x6A),
        track: Color32::from_rgb(0x2C, 0x2C, 0x32),
    };

    pub const fn for_theme(theme: Theme) -> Self {
        match theme {
            Theme::Dark => Self::DARK,
            Theme::Light => Self::LIGHT,
        }
    }

    /// The palette matching the appearance `ui` is drawn with.
    pub fn of(ui: &egui::Ui) -> Self {
        if ui.visuals().dark_mode {
            Self::DARK
        } else {
            Self::LIGHT
        }
    }
}

/// Installs fonts and styles. Call once when the application starts.
pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    for theme in [Theme::Light, Theme::Dark] {
        let palette = Palette::for_theme(theme);
        ctx.style_mut_of(theme, |style| apply(style, &palette));
    }
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/InterVariable.ttf"
        ))),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".to_owned());
    // Icons get a family of their own. As a fallback behind the text font
    // they would lose every code point that font also assigns a glyph to.
    fonts.font_data.insert(
        ICON_FAMILY.to_owned(),
        Arc::new(FontData::from_static(
            egui_phosphor::Variant::Regular.font_bytes(),
        )),
    );
    fonts.families.insert(
        FontFamily::Name(ICON_FAMILY.into()),
        vec![ICON_FAMILY.to_owned()],
    );
    ctx.set_fonts(fonts);
}

const ICON_FAMILY: &str = "icons";

/// The font to draw an icon glyph with.
pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICON_FAMILY.into()))
}

/// An icon glyph as text.
pub fn icon(glyph: &str, size: f32) -> RichText {
    RichText::new(glyph).font(icon_font(size))
}

fn apply(style: &mut Style, palette: &Palette) {
    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(17.0)),
        (TextStyle::Body, FontId::proportional(13.0)),
        (TextStyle::Button, FontId::proportional(13.0)),
        (TextStyle::Small, FontId::proportional(11.5)),
        (TextStyle::Monospace, FontId::monospace(12.0)),
    ]
    .into();
    style.animation_time = 0.12;
    // Text is part of the controls here, not a document to select from.
    style.interaction.selectable_labels = false;

    let spacing = &mut style.spacing;
    spacing.item_spacing = Vec2::new(8.0, 6.0);
    spacing.button_padding = Vec2::new(12.0, 5.0);
    spacing.interact_size = Vec2::new(28.0, 28.0);
    spacing.menu_margin = Margin::same(6);
    spacing.window_margin = Margin::same(20);
    spacing.icon_width = 16.0;
    spacing.icon_width_inner = 9.0;
    spacing.icon_spacing = 8.0;
    spacing.scroll.bar_width = 8.0;
    spacing.scroll.floating = true;

    let radius = CornerRadius::same(RADIUS as u8);
    let visuals = &mut style.visuals;
    visuals.panel_fill = palette.background;
    visuals.window_fill = palette.surface;
    visuals.window_stroke = Stroke::new(1.0, palette.border);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(9);
    visuals.extreme_bg_color = palette.raised;
    visuals.text_edit_bg_color = Some(palette.raised);
    visuals.faint_bg_color = palette.surface;
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.danger;
    visuals.selection.bg_fill = palette.accent.gamma_multiply(0.28);
    visuals.selection.stroke = Stroke::new(1.0, palette.accent);
    visuals.window_shadow = shadow(visuals.dark_mode, 28);
    visuals.popup_shadow = shadow(visuals.dark_mode, 14);

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = palette.surface;
    widgets.noninteractive.weak_bg_fill = palette.surface;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.text);
    widgets.noninteractive.corner_radius = radius;

    for (state, fill) in [
        (&mut widgets.inactive, palette.raised),
        (&mut widgets.hovered, palette.raised_hover),
        (&mut widgets.active, palette.raised_hover),
        (&mut widgets.open, palette.raised_hover),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.0, palette.text);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
}

fn shadow(dark: bool, blur: u8) -> Shadow {
    Shadow {
        offset: [0, (blur / 3) as i8],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 110 } else { 38 }),
    }
}

/// Text in the regular weight.
pub fn regular(text: impl Into<String>) -> RichText {
    RichText::new(text)
}

/// Text slightly heavier than regular, for names and values.
pub fn medium(text: impl Into<String>) -> RichText {
    RichText::new(text).variation(b"wght", 520.0)
}

/// Text for titles.
pub fn semibold(text: impl Into<String>) -> RichText {
    RichText::new(text).variation(b"wght", 620.0)
}
