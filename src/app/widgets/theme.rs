//! Dark graphite theme and embedded Inter fonts.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Shadow, Stroke};

/// App chrome behind everything.
pub const BG: Color32 = Color32::from_rgb(23, 23, 26);
/// Toolbars and the sidebar.
pub const PANEL: Color32 = Color32::from_rgb(32, 32, 36);
/// Neutral surround for judging the image.
pub const CANVAS: Color32 = Color32::from_rgb(43, 43, 43);
/// Inputs, buttons, selected states.
pub const SURFACE: Color32 = Color32::from_rgb(47, 47, 51);
pub const HOVER: Color32 = Color32::from_rgb(56, 56, 61);
pub const PRESSED: Color32 = Color32::from_rgb(66, 66, 72);
/// Active frame cell background in the editor filmstrip.
pub const FILMSTRIP_ACTIVE: Color32 = Color32::from_rgb(78, 78, 84);
/// Hairlines (white at ~7 %).
pub const LINE: Color32 = Color32::from_rgba_premultiplied(18, 18, 18, 18);
pub const TEXT: Color32 = Color32::from_rgb(232, 232, 234);
/// 4.8:1 on the canvas grey, the lightest ground it sits on at rest.
pub const MUTED: Color32 = Color32::from_rgb(156, 156, 162);
pub const FAINT: Color32 = Color32::from_rgb(104, 104, 110);
pub const TRACK: Color32 = Color32::from_rgb(64, 64, 70);
/// Text-selection background.
pub const SELECTION: Color32 = Color32::from_rgb(88, 88, 98);
/// Muted tint for dimmed/disabled imagery.
pub const DISABLED_TINT: Color32 = Color32::from_gray(80);
/// Slider tracks: 3:1 against the panel, as WCAG asks of controls.
pub const SLIDER_TRACK: Color32 = Color32::from_rgb(108, 108, 112);
/// The UI has no hue of its own, so it never tints the picture it frames:
/// selection, fills and the primary button are paper white. Colour is for
/// state only (`OK`, `WARN`, `ERR`).
pub const ACCENT: Color32 = Color32::from_rgb(226, 226, 230);
/// Primary button fill, with `ON_ACCENT` text: 14:1.
pub const ACCENT_FILL: Color32 = Color32::from_rgb(236, 236, 239);
/// Text and marks on `ACCENT_FILL`.
pub const ON_ACCENT: Color32 = Color32::from_rgb(23, 23, 26);
/// Accent at full brightness on hover.
pub const ACCENT_HOVER: Color32 = Color32::WHITE;
/// Corner radius of controls (buttons, inputs, tabs); panels and dialogs use `RADIUS_PANEL`.
pub const RADIUS: u8 = 5;
pub const RADIUS_PANEL: u8 = 10;
pub const OK: Color32 = Color32::from_rgb(98, 186, 120);
pub const WARN: Color32 = Color32::from_rgb(222, 168, 72);
pub const ERR: Color32 = Color32::from_rgb(236, 96, 84);

const MEDIUM: &str = "medium";
const TABULAR: &str = "tabular";

/// Inter Regular with its tabular figures (`tnum`) in place of the
/// proportional ones (egui can't switch OpenType features), so numbers
/// keep their width as a value is dragged. Derived from Inter under the OFL.
pub fn tabular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(TABULAR.into()))
}

/// Inter Medium at `size` (titles, section headers).
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

/// Embed Inter so text renders identically on every OS. egui's own
/// fonts stay behind it as fallback (emoji, rare symbols).
fn install_fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    f.font_data.insert(
        "Inter".into(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    f.font_data.insert(
        "Inter-Medium".into(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/Inter-Medium.ttf"
        ))),
    );
    f.font_data.insert(
        "Inter-Tabular".into(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/Inter-Tabular.ttf"
        ))),
    );
    let prop = f.families.entry(FontFamily::Proportional).or_default();
    let fallback = prop.clone();
    prop.insert(0, "Inter".into());
    let mut tabular = vec!["Inter-Tabular".to_string()];
    tabular.extend(fallback.clone());
    let mut medium = vec!["Inter-Medium".to_string()];
    medium.extend(fallback);
    f.families.insert(FontFamily::Name(MEDIUM.into()), medium);
    f.families.insert(FontFamily::Name(TABULAR.into()), tabular);
    ctx.set_fonts(f);
}

fn visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.extreme_bg_color = BG;
    v.faint_bg_color = SURFACE;
    v.code_bg_color = SURFACE;
    v.hyperlink_color = ACCENT;
    // Text fields stand out from both the panel and the BG banners, and
    // their hints read as hints rather than filled-in values.
    v.text_edit_bg_color = Some(SURFACE);
    v.weak_text_color = Some(FAINT);
    v.disabled_alpha = 0.4;
    v.warn_fg_color = WARN;
    v.error_fg_color = ERR;
    // Text selection is a mid grey; the stroke is the keyboard focus ring.
    v.selection.bg_fill = SELECTION;
    v.selection.stroke = Stroke::new(1.5, ACCENT);
    v.window_corner_radius = CornerRadius::same(RADIUS_PANEL);
    v.menu_corner_radius = CornerRadius::same(7);
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    v.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(100),
    };
    v.handle_shape = egui::style::HandleShape::Circle;
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.weak_bg_fill = PANEL;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.bg_fill = SURFACE;
    w.inactive.weak_bg_fill = SURFACE;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.2, TEXT);
    w.hovered.bg_fill = HOVER;
    w.hovered.weak_bg_fill = HOVER;
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(1.4, TEXT);
    w.active.bg_fill = PRESSED;
    w.active.weak_bg_fill = PRESSED;
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.4, TEXT);
    w.open.bg_fill = HOVER;
    w.open.weak_bg_fill = HOVER;
    w.open.bg_stroke = Stroke::NONE;
    w.open.fg_stroke = Stroke::new(1.2, TEXT);
    for s in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        s.corner_radius = CornerRadius::same(RADIUS);
        s.expansion = 0.0;
    }
    v
}

/// Install fonts and the dark graphite style. Both egui themes get the
/// same visuals so the OS light/dark setting cannot switch them.
pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(egui::Theme::Dark);
    let v = visuals();
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 4.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.window_margin = egui::Margin::same(20);
        use egui::TextStyle::*;
        for (style, font) in [
            (Body, FontId::proportional(13.0)),
            (Button, FontId::proportional(13.0)),
            (Small, FontId::proportional(11.5)),
            (Heading, medium(16.0)),
            (Monospace, FontId::monospace(12.0)),
        ] {
            s.text_styles.insert(style, font);
        }
    });
}
