//! Vector icons and icon buttons.

mod glyphs;

pub use glyphs::paint_icon;

use eframe::egui::{self, Color32, Response, Sense, Ui, Vec2};

use super::theme;

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    /// Four squares: the roll's grid view.
    Grid,
    RotateLeft,
    RotateRight,
    Eyedropper,
    Folder,
    Warn,
    More,
    Close,
    /// A rejected frame: a struck circle, so it doesn't read as "close".
    Reject,
    /// View toggles of the editor's bottom bar.
    Before,
    Split,
    Flag,
    /// Back to the default value: an arrow turning anticlockwise.
    Reset,
    /// Undo and redo: the reset arrow, pointing back and forth.
    /// Crop bar: portrait / landscape swap, mirror, and the level line.
    Flip,
    Level,
    /// The crop tool: two overlapping corner brackets.
    Crop,
    /// Spot healing: a sticking plaster.
    Heal,
    /// Dodge & burn: a darkroom dodging wand, its disc half dark.
    Burn,
    /// The crop's aspect lock, closed and open.
    Lock,
    Unlock,
}

/// Toolbar icon button: muted glyph that brightens on hover; `selected`
/// shows a soft surface behind it.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    tip: &str,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    icon_button_tinted(ui, icon, tip, selected, enabled, None)
}

/// [`icon_button`] with a fixed glyph colour (e.g. the accent export icon).
pub fn icon_button_tinted(
    ui: &mut Ui,
    icon: Icon,
    tip: &str,
    selected: bool,
    enabled: bool,
    tint: Option<Color32>,
) -> egui::Response {
    sized_icon_button(
        ui,
        IconButtonSpec {
            icon,
            tip,
            selected,
            enabled,
            tint,
            size: egui::vec2(32.0, 28.0),
            pad: 8.0,
        },
    )
}

/// Larger [`icon_button_tinted`] for the editor's top bar.
pub fn bar_button(
    ui: &mut Ui,
    icon: Icon,
    tip: &str,
    selected: bool,
    enabled: bool,
    tint: Option<Color32>,
) -> egui::Response {
    sized_icon_button(
        ui,
        IconButtonSpec {
            icon,
            tip,
            selected,
            enabled,
            tint,
            size: egui::vec2(40.0, 34.0),
            pad: 7.0,
        },
    )
}

/// Editor tool-strip button: enabled and untinted, with the tool strip's
/// tight 3-point padding.
pub fn tool_button(ui: &mut Ui, icon: Icon, tip: &str, selected: bool, size: Vec2) -> Response {
    sized_icon_button(
        ui,
        IconButtonSpec {
            icon,
            tip,
            selected,
            enabled: true,
            tint: None,
            size,
            pad: 3.0,
        },
    )
}

/// Parameters for [`sized_icon_button`], grouped so call sites stay readable
/// and adding a parameter does not widen a long argument list.
struct IconButtonSpec<'a> {
    icon: Icon,
    tip: &'a str,
    selected: bool,
    enabled: bool,
    tint: Option<Color32>,
    size: egui::Vec2,
    pad: f32,
}

fn sized_icon_button(ui: &mut Ui, spec: IconButtonSpec<'_>) -> egui::Response {
    let IconButtonSpec {
        icon,
        tip,
        selected,
        enabled,
        tint,
        size,
        pad,
    } = spec;
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    let hot = resp.hovered() && enabled;
    // Hover fades in over 100 ms rather than snapping.
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("hot"), hot, 0.1);
    if selected {
        p.rect_filled(rect, theme::RADIUS as f32, theme::HOVER);
    } else if t > 0.0 {
        p.rect_filled(rect, theme::RADIUS as f32, theme::SURFACE.gamma_multiply(t));
    }
    let col = match (enabled, tint) {
        (false, _) => theme::FAINT,
        (true, Some(t)) => t,
        (true, None) if hot || selected => theme::TEXT,
        (true, None) => theme::MUTED,
    };
    paint_icon(p, rect.shrink2(egui::vec2(pad, pad - 2.0)), icon, col);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tip));
    resp.on_hover_text(tip)
}
