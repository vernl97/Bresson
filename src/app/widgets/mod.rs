//! Shared controls and the dark graphite theme. Controls follow the plugin's
//! conventions: click a slider label (or double-click its track) to reset,
//! and typed values may exceed the slider range.

mod form;
mod histogram;
mod icons;
mod slider;
pub mod theme;

use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui};

pub use form::{
    FORM_LABEL_W, checkbox, combo, combo_row, fl_combo, fold_section, form, form_disclosure,
    form_heading, form_label, form_text, form_with, reset_section_gap, scroll_fade, stock_combo,
};
pub use histogram::{HistRegion, curves_plot, grad, histogram};
pub use icons::{Icon, bar_button, icon_button, icon_button_tinted, paint_icon, sized_icon_button};
pub use slider::{LABEL_W, Slider, mini_slider};

/// Platform-correct label for a shortcut (`⌘Z` on macOS, `Ctrl+Z` elsewhere).
pub fn shortcut(ctx: &egui::Context, mods: egui::Modifiers, key: egui::Key) -> String {
    // egui spells some keys out ("OpenBracket") off macOS; show the symbol.
    ctx.format_shortcut(&egui::KeyboardShortcut::new(mods, key))
        .replace("OpenBracket", "[")
        .replace("CloseBracket", "]")
        .replace("Escape", "Esc")
}

/// Modal dialog in the app's panel chrome, `width` points wide.
pub fn modal<R>(
    ctx: &egui::Context,
    id: &str,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::ModalResponse<R> {
    let frame = egui::Frame::new()
        .fill(theme::PANEL)
        .stroke(egui::Stroke::new(1.0, theme::LINE))
        .corner_radius(theme::RADIUS_PANEL as f32)
        .inner_margin(egui::Margin::same(22))
        .shadow(ctx.global_style().visuals.window_shadow);
    egui::Modal::new(egui::Id::new(id))
        .backdrop_color(Color32::from_black_alpha(150))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            add(ui)
        })
}

/// Accent-filled call-to-action button.
pub fn primary<'a>(text: &str) -> egui::Button<'a> {
    egui::Button::new(
        egui::RichText::new(text)
            .font(theme::medium(13.0))
            .color(theme::ON_ACCENT),
    )
    .fill(theme::ACCENT_FILL)
    .corner_radius(theme::RADIUS as f32)
    .min_size(egui::vec2(0.0, 28.0))
}

/// Quiet secondary button.
pub fn ghost<'a>(text: &str) -> egui::Button<'a> {
    egui::Button::new(egui::RichText::new(text).color(theme::TEXT))
        .corner_radius(theme::RADIUS as f32)
        .min_size(egui::vec2(0.0, 28.0))
}

/// Segmented control (pill buttons).
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, v: &mut T, items: &[(T, &str)]) -> bool {
    segmented_locked(ui, v, items, &[], "")
}

/// Segmented control where the options in `locked` are greyed out and not
/// selectable (`lock_tip` explains why on hover).
pub fn segmented_locked<T: Copy + PartialEq>(
    ui: &mut Ui,
    v: &mut T,
    items: &[(T, &str)],
    locked: &[T],
    lock_tip: &str,
) -> bool {
    let mut changed = false;
    let w = (ui.available_width() - 4.0) / items.len() as f32;
    egui::Frame::new()
        .fill(theme::BG)
        .corner_radius(theme::RADIUS as f32 + 1.0)
        .inner_margin(2.0)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(|ui| {
                for (t, name) in items {
                    let sel = *v == *t;
                    let is_locked = locked.contains(t);
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(w - 0.5, 24.0),
                        if is_locked {
                            Sense::hover()
                        } else {
                            Sense::click()
                        },
                    );
                    let resp = if is_locked && !lock_tip.is_empty() {
                        resp.on_hover_text(lock_tip)
                    } else {
                        resp
                    };
                    if sel {
                        ui.painter()
                            .rect_filled(rect, theme::RADIUS as f32, theme::HOVER);
                    }
                    let hot = resp.hovered() && !is_locked;
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        *name,
                        if sel {
                            theme::medium(12.5)
                        } else {
                            egui::FontId::proportional(12.5)
                        },
                        if is_locked {
                            theme::FAINT
                        } else if sel || hot {
                            theme::TEXT
                        } else {
                            theme::MUTED
                        },
                    );
                    if resp.clicked() && !sel && !is_locked {
                        *v = *t;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// A path with the home folder written as `~`.
pub fn short_path(path: &str) -> String {
    let home = dirs::home_dir().map(|h| h.display().to_string());
    match home.as_deref().and_then(|h| path.strip_prefix(h)) {
        Some(rest) if rest.starts_with('/') || rest.is_empty() => format!("~{rest}"),
        _ => path.to_string(),
    }
}

/// While files are dragged over the window: an accent outline and what letting
/// go does. Drops are handled in `NlpApp::logic`.
pub fn drop_overlay(ctx: &egui::Context) {
    if ctx.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let p = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("drop_overlay"),
    ));
    let r = ctx.content_rect().shrink(10.0);
    p.rect(
        r,
        12.0,
        theme::BG.gamma_multiply(0.82),
        egui::Stroke::new(1.5, theme::ACCENT),
        egui::StrokeKind::Inside,
    );
    let c = r.center();
    paint_icon(
        &p,
        Rect::from_center_size(c - egui::vec2(0.0, 22.0), egui::vec2(34.0, 34.0)),
        Icon::Folder,
        theme::ACCENT,
    );
    p.text(
        c + egui::vec2(0.0, 16.0),
        egui::Align2::CENTER_CENTER,
        "Drop to open",
        theme::medium(15.0),
        theme::ACCENT,
    );
}

/// Small faint path that keeps its end when it doesn't fit ("…/roll/Positives"),
/// with the home folder shown as `~` and the full path on hover.
pub fn path_label(ui: &mut Ui, path: &str) -> egui::Response {
    let short = short_path(path);
    let font = FontId::proportional(11.0);
    let max_w = ui.available_width();
    let fits = |t: &str| {
        ui.fonts_mut(|f| {
            f.layout_no_wrap(t.to_string(), font.clone(), theme::FAINT)
                .size()
                .x
        }) <= max_w
    };
    let mut text = short.clone();
    let mut cut = 0;
    while !fits(&text) && cut < short.len() {
        cut = short[cut..]
            .char_indices()
            .nth(1)
            .map_or(short.len(), |(k, _)| cut + k);
        text = format!("…{}", &short[cut..]);
    }
    ui.add(egui::Label::new(
        egui::RichText::new(text).font(font).color(theme::FAINT),
    ))
    .on_hover_text(path)
}

/// Small line chevron centred on `c`: pointing down when `down`, else right.
pub fn chevron(p: &egui::Painter, c: egui::Pos2, down: bool, color: Color32) {
    let pts = if down {
        vec![
            c + egui::vec2(-3.5, -1.75),
            c + egui::vec2(0.0, 1.75),
            c + egui::vec2(3.5, -1.75),
        ]
    } else {
        vec![
            c + egui::vec2(-1.75, -3.5),
            c + egui::vec2(1.75, 0.0),
            c + egui::vec2(-1.75, 3.5),
        ]
    };
    p.add(egui::Shape::line(pts, egui::Stroke::new(1.4, color)));
}

/// Rounded translucent label drawn over the canvas.
pub fn pill(p: &egui::Painter, center: egui::Pos2, text: &str) -> Rect {
    let g = p.layout_no_wrap(text.to_string(), theme::medium(12.0), theme::TEXT);
    let r = Rect::from_center_size(center, g.size() + egui::vec2(22.0, 10.0));
    p.rect_filled(r, r.height() / 2.0, Color32::from_black_alpha(170));
    p.galley(r.center() - g.size() / 2.0, g, theme::TEXT);
    r
}

/// How far the sidebar's content is inset from the panel edge (left, right
/// including the scrollbar gutter): bands and rules paint out to the edge.
const SIDEBAR_INSET: (f32, f32) = (16.0, 16.0);

/// `rect` stretched across the whole sidebar width.
pub fn bleed(rect: Rect) -> Rect {
    Rect::from_min_max(
        egui::pos2(rect.left() - SIDEBAR_INSET.0, rect.top()),
        egui::pos2(rect.right() + SIDEBAR_INSET.1, rect.bottom()),
    )
}

/// A dark full-width rule between groups of slider rows.
pub fn group_divider(ui: &mut Ui) {
    ui.add_space(5.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 2.0), Sense::hover());
    let band = bleed(rect);
    ui.painter()
        .with_clip_rect(band.expand(1.0))
        .rect_filled(band, 0.0, theme::BG);
    ui.add_space(5.0);
}

/// Compact pill-shaped chip with a downward chevron for opening a dialog or menu.
pub fn dropdown_chip(
    ui: &mut Ui,
    label: &str,
    placeholder: bool,
    enabled: bool,
    tip: &str,
) -> egui::Response {
    const CHEVRON_W: f32 = 12.0;
    let font = egui::TextStyle::Small.resolve(ui.style());
    let size = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), theme::MUTED)
        .size();
    let (rect, mut resp) = ui.allocate_exact_size(
        size + egui::vec2(14.0 + CHEVRON_W, 6.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hot = resp.hovered() && enabled;
    let (fill, ink) = if hot {
        (theme::HOVER, theme::TEXT)
    } else if placeholder {
        (theme::SURFACE, theme::FAINT)
    } else {
        (theme::SURFACE, theme::MUTED)
    };
    let p = ui.painter();
    p.rect_filled(rect, 5.0, fill);
    if hot {
        p.rect_stroke(
            rect,
            5.0,
            egui::Stroke::new(1.0, theme::PRESSED),
            egui::StrokeKind::Inside,
        );
    }
    let g = p.layout_no_wrap(label.to_string(), font, ink);
    let text_at = egui::pos2(rect.left() + 7.0, rect.center().y - g.size().y / 2.0);
    p.galley(text_at, g, ink);
    let cc = egui::pos2(rect.right() - CHEVRON_W / 2.0 - 2.0, rect.center().y);
    let (w, h) = (2.8, 1.6);
    for seg in [
        [cc + egui::vec2(-w, -h), cc + egui::vec2(0.0, h)],
        [cc + egui::vec2(0.0, h), cc + egui::vec2(w, -h)],
    ] {
        p.line_segment(seg, egui::Stroke::new(1.2, ink));
    }
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(tip)
}
