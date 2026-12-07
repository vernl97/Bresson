//! Slim labelled slider builder and toolbar mini-slider.

use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui};

use super::form::form_label_w;
use super::histogram::gradient_rect;
use super::icons::{Icon, paint_icon};
use super::{bleed, theme};

/// Width of the label column of slider rows.
pub const LABEL_W: f32 = 76.0;
/// Gap between the label and the track, wide enough that a knob at the
/// track's left end (radius 7 plus its ring) stays clear of the label.
pub const TRACK_GAP: f32 = 11.0;

/// Slim slider: label + value on one row, track below. Double-click the
/// track or click the label to reset; the value can be typed past the range.
pub struct Slider<'a> {
    label: &'a str,
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    default: f32,
    origin: Option<f32>,
    decimals: usize,
    unit: &'a str,
    tip: &'a str,
    gradient: Option<(Color32, Color32)>,
    auto: bool,
}

impl<'a> Slider<'a> {
    pub fn new(label: &'a str, value: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        Self {
            label,
            value,
            range,
            default: 0.0,
            origin: None,
            decimals: 0,
            unit: "",
            tip: "",
            gradient: None,
            auto: false,
        }
    }

    pub fn u8(label: &'a str, value: &'a mut u8, range: RangeInclusive<u8>) -> SliderU8<'a> {
        let default = *range.start();
        SliderU8 {
            label,
            value,
            range,
            default,
            origin: None,
            tip: "",
        }
    }

    pub fn default(mut self, default: f32) -> Self {
        self.default = default;
        self
    }

    #[allow(dead_code)]
    pub fn origin(mut self, origin: f32) -> Self {
        self.origin = Some(origin);
        self
    }

    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    pub fn unit(mut self, unit: &'a str) -> Self {
        self.unit = unit;
        self
    }

    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = tip;
        self
    }

    pub fn gradient(mut self, gradient: (Color32, Color32)) -> Self {
        self.gradient = Some(gradient);
        self
    }

    pub fn auto(mut self, auto: bool) -> Self {
        self.auto = auto;
        self
    }

    pub fn show(self, ui: &mut Ui) -> bool {
        self.show_active(ui).0
    }

    pub fn show_active(self, ui: &mut Ui) -> (bool, bool) {
        let Self {
            label,
            value: v,
            range,
            default,
            origin,
            decimals,
            unit,
            tip,
            gradient,
            auto,
        } = self;
        let mut changed = false;
        let mut active = false;
        let (lo, hi) = (*range.start(), *range.end());
        let modified = (*v - default).abs() > 1e-6;
        // One compact row, as in Lightroom: label, track, value.
        const VALUE_W: f32 = 42.0;
        let (row, resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 24.0),
            Sense::click_and_drag(),
        );
        let form_w = form_label_w(ui);
        let label_w = form_w.unwrap_or(LABEL_W);
        let label_rect = Rect::from_min_size(row.min, egui::vec2(label_w, row.height()));
        let value_rect = Rect::from_min_max(egui::pos2(row.right() - VALUE_W, row.top()), row.max);
        let label_left = ui
            .scope_builder(
                egui::UiBuilder::new()
                    .max_rect(label_rect)
                    .layout(if form_w.is_some() {
                        egui::Layout::left_to_right(egui::Align::Center)
                    } else {
                        egui::Layout::right_to_left(egui::Align::Center)
                    }),
                |ui| {
                    let l = ui.add(
                        egui::Label::new(egui::RichText::new(label).color(if modified {
                            theme::TEXT
                        } else {
                            theme::MUTED
                        }))
                        .truncate()
                        .sense(Sense::click()),
                    );
                    let left = l.rect.left();
                    let l = l.on_hover_text(if tip.is_empty() {
                        "Click to reset".to_string()
                    } else {
                        format!("{tip}\n\nClick the label to reset.")
                    });
                    if l.clicked() && modified {
                        *v = default;
                        changed = true;
                    }
                    left
                },
            )
            .inner;
        if auto && !modified && form_w.is_none() {
            ui.painter().text(
                egui::pos2(label_left - 6.0, row.center().y),
                egui::Align2::RIGHT_CENTER,
                "auto",
                FontId::proportional(10.5),
                theme::MUTED,
            );
        }
        // A dot left of the label marks the edit; hovering the row turns it into
        // a reset button, like the section headers.
        if modified && form_w.is_none() {
            let c = egui::pos2(label_left - 9.0, row.center().y);
            let hit = Rect::from_center_size(c, egui::vec2(16.0, row.height()));
            let p = ui.painter().with_clip_rect(bleed(row));
            if ui.rect_contains_pointer(row.union(hit)) {
                let r = ui
                    .interact(hit, ui.id().with((label, "reset")), Sense::click())
                    .on_hover_text("Reset")
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let color = if r.hovered() {
                    theme::TEXT
                } else {
                    theme::MUTED
                };
                paint_icon(
                    &p,
                    Rect::from_center_size(c, egui::vec2(12.0, 12.0)),
                    Icon::Reset,
                    color,
                );
                if r.clicked() {
                    *v = default;
                    changed = true;
                }
            } else {
                p.circle_filled(c, 2.5, theme::ACCENT);
            }
        }
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(value_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| {
                // Bipolar values show their sign, whatever the slider resets to.
                let signed = default == 0.0 || gradient.is_some();
                let fmt = move |x: f64, _r: RangeInclusive<usize>| {
                    // Whatever rounds to nothing is plain zero: no "+0.0" or "-0.0".
                    let m = 10f64.powi(decimals as i32);
                    let x = (x * m).round() / m + 0.0;
                    let s = format!("{:.*}", decimals, x);
                    if x > 0.0 && signed {
                        format!("+{s}")
                    } else {
                        s
                    }
                };
                // Frameless value, editable by click (type) or horizontal drag.
                // The box hugs its text and is as tall as the row, so values
                // right-align and sit on the label's baseline.
                ui.spacing_mut().interact_size = egui::vec2(0.0, 24.0);
                ui.spacing_mut().button_padding = egui::vec2(0.0, 0.0);
                let vis = &mut ui.visuals_mut().widgets;
                for w in [&mut vis.inactive, &mut vis.hovered] {
                    w.bg_stroke = egui::Stroke::NONE;
                    w.weak_bg_fill = Color32::TRANSPARENT;
                    w.bg_fill = Color32::TRANSPARENT;
                }
                vis.inactive.fg_stroke.color = theme::MUTED;
                // Test harnesses and the like may not have installed the app's fonts.
                if ui.fonts(|f| f.families().contains(&theme::tabular(13.0).family)) {
                    ui.style_mut().override_font_id = Some(theme::tabular(13.0));
                }
                let dv = egui::DragValue::new(v)
                    .speed((hi - lo) as f64 / 400.0)
                    .max_decimals(decimals)
                    .custom_formatter(fmt)
                    .suffix(unit);
                let r = ui.add(dv.update_while_editing(false));
                if r.changed() {
                    changed = true;
                }
                active |= r.dragged() || r.is_pointer_button_down_on();
            },
        );
        let track = Rect::from_min_max(
            egui::pos2(label_rect.right() + TRACK_GAP, row.center().y - 1.0),
            egui::pos2(value_rect.left() - 5.0, row.center().y + 1.0),
        );
        let to_x = |val: f32| track.left() + track.width() * ((val - lo) / (hi - lo)).clamp(0.0, 1.0);
        if resp.double_clicked() {
            *v = default;
            changed = true;
        } else if (resp.dragged() || resp.clicked())
            && let Some(pos) = resp.interact_pointer_pos()
        {
            // Shift while dragging: relative moves at a tenth of the speed.
            let fine = resp.dragged() && ui.input(|i| i.modifiers.shift);
            let mut nv = if fine {
                (*v + resp.drag_delta().x / track.width() * (hi - lo) * 0.1).clamp(lo, hi)
            } else {
                let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
                lo + t * (hi - lo)
            };
            let places = decimals + usize::from(fine);
            let m = 10f32.powi(places as i32);
            nv = (nv * m).round() / m;
            if (nv - *v).abs() > 1e-6 {
                *v = nv;
                changed = true;
            }
        }
        let hot = resp.hovered() || resp.dragged();
        let p = ui.painter();
        match gradient {
            Some((a, b)) => {
                // Quiet at rest, so the tracks don't compete with the picture.
                let strength = if hot { 0.9 } else { 0.6 };
                let a = a.gamma_multiply(strength);
                let b = b.gamma_multiply(strength);
                gradient_rect(ui, track.expand2(egui::vec2(0.0, 0.5)), a, b)
            }
            None => {
                p.rect_filled(track, 1.0, theme::SLIDER_TRACK);
                let fill_base = origin.unwrap_or(default);
                let z = to_x(fill_base.clamp(lo, hi));
                let k = to_x(*v);
                let fill = Rect::from_min_max(
                    egui::pos2(z.min(k), track.top()),
                    egui::pos2(z.max(k), track.bottom()),
                );
                p.rect_filled(fill, 1.0, theme::ACCENT);
            }
        }
        // A tick at the default value, so the neutral position is visible.
        if default > lo && default < hi && (*v - default).abs() > (hi - lo) * 0.02 {
            let x = to_x(default);
            p.vline(
                x,
                track.center().y - 4.0..=track.center().y + 4.0,
                egui::Stroke::new(1.0, theme::FAINT),
            );
        }
        let knob = egui::pos2(to_x(*v), track.center().y);
        if hot {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        p.circle(
            knob,
            if hot { 7.0 } else { 6.0 },
            theme::TEXT,
            egui::Stroke::new(2.0, theme::PANEL),
        );
        (
            changed,
            active || resp.dragged() || resp.is_pointer_button_down_on(),
        )
    }
}

/// [`Slider`] bound to a `u8` value.
pub struct SliderU8<'a> {
    label: &'a str,
    value: &'a mut u8,
    range: RangeInclusive<u8>,
    default: u8,
    origin: Option<f32>,
    tip: &'a str,
}

impl<'a> SliderU8<'a> {
    pub fn default(mut self, default: u8) -> Self {
        self.default = default;
        self
    }

    pub fn origin(mut self, origin: f32) -> Self {
        self.origin = Some(origin);
        self
    }

    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = tip;
        self
    }

    pub fn show(self, ui: &mut Ui) -> bool {
        let mut f = *self.value as f32;
        let mut s = Slider::new(
            self.label,
            &mut f,
            *self.range.start() as f32..=*self.range.end() as f32,
        )
        .default(self.default as f32)
        .tip(self.tip);
        if let Some(o) = self.origin {
            s = s.origin(o);
        }
        let ch = s.show(ui);
        if ch {
            *self.value = f
                .round()
                .clamp(*self.range.start() as f32, *self.range.end() as f32)
                as u8;
        }
        ch
    }
}

/// Bare slim slider (track and knob, no label or value) for toolbars,
/// drawn like [`Slider`].
pub fn mini_slider(
    ui: &mut Ui,
    v: &mut f32,
    range: RangeInclusive<f32>,
    width: f32,
) -> egui::Response {
    let (lo, hi) = (*range.start(), *range.end());
    let (rect, mut resp) = ui.allocate_exact_size(egui::vec2(width, 18.0), Sense::click_and_drag());
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + 6.0, rect.center().y - 1.0),
        egui::pos2(rect.right() - 6.0, rect.center().y + 1.0),
    );
    if (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let nv = lo + t * (hi - lo);
        if (nv - *v).abs() > 1e-3 {
            *v = nv;
            resp.mark_changed();
        }
    }
    let hot = resp.hovered() || resp.dragged();
    let p = ui.painter();
    let x = track.left() + track.width() * ((*v - lo) / (hi - lo)).clamp(0.0, 1.0);
    p.rect_filled(track, 1.0, theme::SLIDER_TRACK);
    p.rect_filled(
        Rect::from_min_max(track.left_top(), egui::pos2(x, track.bottom())),
        1.0,
        theme::MUTED,
    );
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    p.circle(
        egui::pos2(x, track.center().y),
        if hot { 6.0 } else { 5.0 },
        theme::TEXT,
        egui::Stroke::new(2.0, theme::BG),
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    /// The dot beside an edited slider's label becomes a reset button on hover.
    #[test]
    fn edited_slider_resets_from_the_dot_beside_its_label() {
        let mut h = Harness::new_ui_state(
            |ui, v: &mut f32| {
                ui.add_space(0.0);
                ui.horizontal(|ui| {
                    ui.add_space(40.0);
                    ui.vertical(|ui| {
                        Slider::new("Exposure", v, -5.0..=5.0)
                            .decimals(1)
                            .show(ui);
                    });
                });
            },
            2.0f32,
        );
        h.run();
        let label = h.get_by_label("Exposure").rect();
        let dot = egui::pos2(label.min.x - 9.0, (label.min.y + label.max.y) / 2.0);
        h.event(egui::Event::PointerMoved(dot));
        h.run();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: dot,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.run();
        }
        assert_eq!(*h.state(), 0.0);
    }
}
