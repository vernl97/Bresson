//! The editor's sidebar: histogram, tool strip, Convert and the adjustment sections.

use eframe::egui::{self, RichText, Sense, vec2};

use super::{ColorTab, HistView, Pick};
use crate::app::NlpApp;
use crate::app::widgets::{self, Icon, icon_button, theme};
use crate::engine::settings::*;

mod film;
mod sections;
#[cfg(test)]
mod tests;
mod tools;

/// The sidebar's gutter on the right, shared with its scroll bar. With the panel's
/// margin it makes the content's right edge match its left (16 pt).
pub(super) const SCROLL_GUTTER: f32 = 10.0;

/// Sidebar sections that can be reset on their own.
#[derive(Clone, Copy)]
pub(super) enum Section {
    /// White balance and tone together, like Lightroom's Basic panel.
    Basic,
    Tone,
    WhiteBalance,
    /// Hyper Tone, glow, fade and clipping.
    PrintCharacter,
    /// Colour toning, saturation and LUT.
    Colour,
}

/// Tint ±150 spans the same range as ±50 of magenta filtration.
pub(super) const TINT_PER_FILTRATION: f32 = 3.0;

macro_rules! differs {
    ($s:expr, $r:expr; $($f:ident),*) => { false $(|| $s.$f != $r.$f)* };
}
macro_rules! take {
    ($s:expr, $r:expr; $($f:ident),*) => {{ $( $s.$f = $r.$f.clone(); )* }};
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::Basic => "Basic",
            Section::Tone => "Tone",
            Section::WhiteBalance => "White balance",
            Section::PrintCharacter => "Finishing",
            Section::Colour => "Colour",
        }
    }

    /// Whether `s` differs from the reference `r` in this section.
    fn modified(self, s: &Settings, r: &Settings) -> bool {
        match self {
            Section::Basic => Section::Tone.modified(s, r) || Section::WhiteBalance.modified(s, r),
            Section::Tone => differs!(s, r; tone_profile, print_exposure, brightness, contrast,
                highlights, shadows, whites, blacks),
            Section::WhiteBalance => s.wb_mode != r.wb_mode,
            Section::PrintCharacter => differs!(s, r; glow, fade, chroma_denoise),
            Section::Colour => differs!(s, r; mid_cyan, mid_tint, mid_temp, high_cyan, high_tint,
                high_temp, high_range, shadow_cyan, shadow_tint, shadow_temp, shadow_range,
                lut, lut_strength, post_saturation),
        }
    }

    pub(super) fn reset(self, s: &mut Settings, r: &Settings) {
        match self {
            Section::Basic => {
                Section::Tone.reset(s, r);
                Section::WhiteBalance.reset(s, r);
            }
            Section::Tone => take!(s, r; tone_profile, print_exposure, brightness, contrast,
                highlights, shadows, whites, blacks),
            Section::WhiteBalance => take!(s, r; wb_mode, wb_temp, wb_tint),
            Section::PrintCharacter => take!(s, r; glow, fade, chroma_denoise),
            Section::Colour => take!(s, r; mid_cyan, mid_tint, mid_temp, high_cyan, high_tint,
                high_temp, high_range, shadow_cyan, shadow_tint, shadow_temp, shadow_range,
                lut, lut_strength, post_saturation),
        }
    }
}

/// A small muted caption over a group of sliders, aligned with their labels.
pub(super) fn caption(ui: &mut egui::Ui, text: &str) {
    let (cap, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    ui.painter().text(
        cap.left_center() + vec2(widgets::LABEL_W, 0.0),
        egui::Align2::RIGHT_CENTER,
        text,
        egui::FontId::proportional(11.0),
        theme::MUTED,
    );
}

/// A section header that marks edits and resets the section on request;
/// returns whether it is open.
pub(super) fn section(
    ui: &mut egui::Ui,
    sec: Section,
    s: &mut Settings,
    r: &Settings,
    open: bool,
) -> bool {
    let (open, reset) = widgets::fold_section(ui, sec.title(), open, sec.modified(s, r));
    if reset {
        sec.reset(s, r);
    }
    open
}

impl NlpApp {
    /// The histogram, or the print curves when the ⋯ menu has them on. Like Lightroom's, the
    /// five regions are drag handles for Blacks, Shadows, Exposure, Highlights and Whites, and the corner
    /// triangles toggle the clipping view.
    fn histogram_panel(&mut self, ui: &mut egui::Ui, i: usize, s: &mut Settings) {
        ui.add_space(10.0);
        if self.editor.hist_view == HistView::Curves && !self.editor.preview.curves.is_empty() {
            widgets::curves_plot(
                ui,
                &self.editor.preview.curves,
                vec2(ui.available_width(), 96.0),
            );
            ui.add_space(2.0);
            return;
        }
        use widgets::HistRegion as R;
        let editable = self.frames[i].sc.is_converted() && !self.editor.before;
        let fmt = |v: f32, stops: bool| {
            if stops {
                format!("{v:+.1}")
            } else {
                format!("{v:+.0}")
            }
        };
        let values = editable.then(|| {
            [
                fmt(s.blacks, false),
                fmt(s.shadows, false),
                fmt(s.print_exposure, true),
                fmt(s.highlights, false),
                fmt(s.whites, false),
            ]
        });
        let ev = widgets::histogram(
            ui,
            &self.editor.preview.hist,
            vec2(ui.available_width(), 96.0),
            self.editor.preview.hist_frozen,
            self.editor.clip_view,
            values,
        );
        if ev.clip_toggle {
            self.editor.clip_view = !self.editor.clip_view;
            self.editor.preview.dirty = true;
        }
        // Points of drag per full slider range, and the field each region owns.
        fn field(s: &mut Settings, r: R) -> (&mut f32, f32, f32) {
            match r {
                R::Blacks => (&mut s.blacks, 100.0, 0.4),
                R::Darks => (&mut s.shadows, 50.0, 0.4),
                R::Exposure => (&mut s.print_exposure, 5.0, 0.02),
                R::Lights => (&mut s.highlights, 50.0, 0.4),
                R::Whites => (&mut s.whites, 100.0, 0.4),
            }
        }
        if let Some((r, dx)) = ev.drag {
            let (v, lim, per_px) = field(s, r);
            *v = (*v + dx * per_px).clamp(-lim, lim);
        }
        if let Some(r) = ev.reset {
            *field(s, r).0 = 0.0;
        }
        ui.add_space(2.0);
    }

    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui, i: usize, s: &mut Settings) {
        egui::Frame::new()
            .inner_margin(egui::Margin {
                right: SCROLL_GUTTER as i8,
                ..Default::default()
            })
            .show(ui, |ui| {
                self.histogram_panel(ui, i, s);
                self.tool_strip(ui, i);
                self.crop_panel(ui, i);
                self.heal_panel(ui, s);
                self.burn_panel(ui, s);
            });
        ui.add_space(8.0);
        widgets::reset_section_gap(ui);
        self.film_dialog(ui, i, s);
        let needs_convert = self.needs_convert(i, s);
        // The edit's actions, at the bottom: Convert while the frame needs it,
        // otherwise Copy from last and Reset.
        egui::Panel::bottom("sidebar_actions")
            .exact_size(44.0)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                top: 8,
                right: SCROLL_GUTTER as i8,
                ..Default::default()
            }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let w = ui.available_width();
                    if needs_convert {
                        ui.allocate_ui(vec2(w, 32.0), |ui| self.convert_button(ui, i, s));
                    } else {
                        let bw = (w - 6.0) / 2.0;
                        let prev = self.editor.prev_edit.clone();
                        if ui
                            .add_enabled(
                                prev.is_some(),
                                widgets::ghost("Copy from last").min_size(vec2(bw, 32.0)),
                            )
                            .on_hover_text(
                                "Apply the settings of the frame you edited before this one",
                            )
                            .clicked()
                            && let Some(p) = prev
                        {
                            self.paste_edit_to(vec![i], &p);
                        }
                        // An auto WB's Temp / Tint are its result, not an edit.
                        let mut defaults = s.clone();
                        self.reset_edits(i, &mut defaults);
                        if defaults.wb_mode == s.wb_mode {
                            defaults.wb_temp = s.wb_temp;
                            defaults.wb_tint = s.wb_tint;
                        }
                        if ui
                            .add_enabled(
                                defaults != *s,
                                widgets::ghost("Reset frame").min_size(vec2(bw, 32.0)),
                            )
                            .on_hover_text(
                                "Reset all edits to the defaults (Undo brings them back)",
                            )
                            .on_disabled_hover_text("This frame has no edits to reset")
                            .clicked()
                        {
                            self.reset_edits(i, s);
                        }
                    }
                });
            });
        // The handle stays visible while the panel has more below the fold.
        ui.spacing_mut().scroll.dormant_handle_opacity = 0.6;
        let scroll = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Section open states are remembered by id; scoping the ids to
                // this photo makes each one open with its default state.
                ui.push_id(self.editor.epoch, |ui| {
                    ui.set_width(ui.available_width() - SCROLL_GUTTER);
                    if self.frames[i].sc.is_converted() {
                        self.adjust_sections(ui, s);
                    } else {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(
                                "This negative is not converted yet. Convert it to edit its \
                                 tone and colour; the film details are kept either way.",
                            )
                            .small()
                            .color(theme::MUTED),
                        );
                    }
                    ui.add_space(16.0);
                });
            });
        // More below the fold: fade the last rows, so it doesn't look like the end.
        let hidden = scroll.content_size.y - scroll.state.offset.y - scroll.inner_rect.height();
        if hidden > 1.0 {
            widgets::scroll_fade(ui, scroll.inner_rect);
        }
    }

    fn convert_button(&mut self, ui: &mut egui::Ui, i: usize, s: &Settings) {
        let f = &self.frames[i];
        let converted = f.sc.is_converted();
        let stale =
            f.sc.analysis
                .as_ref()
                .map(|a| a.key != s.analysis_key())
                .unwrap_or(false);
        let label = match (converted, stale) {
            (false, _) => "Convert negative",
            (true, true) => "Re-convert (settings changed)",
            (true, false) => "Re-convert",
        };
        let btn = if !converted || stale {
            widgets::primary(label)
        } else {
            widgets::ghost(label)
        };
        if ui
            .add_sized([ui.available_width(), 32.0], btn)
            .on_hover_text("Choose the conversion options and analyse this frame")
            .clicked()
        {
            self.frames[i].sc.settings = s.clone();
            self.open_convert_dialog(vec![i], false);
        }
    }

    /// Unconverted, or the analysis inputs changed since the last convert.
    fn needs_convert(&self, i: usize, s: &Settings) -> bool {
        let f = &self.frames[i];
        !f.sc.is_converted()
            || f.sc
                .analysis
                .as_ref()
                .map(|a| a.key != s.analysis_key())
                .unwrap_or(false)
    }

    /// White balance dropdown row with its neutral eyedropper button.
    fn wb_row(&mut self, ui: &mut egui::Ui, wb_mode: &mut WbMode) {
        const PICKER_W: f32 = 32.0;
        let wb_key = widgets::shortcut(ui.ctx(), egui::Modifiers::NONE, egui::Key::W);
        let tip = format!("Pick a neutral grey in the image ({wb_key})");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            widgets::combo_row(ui, "WB", wb_mode, WbMode::ALL, WbMode::label, PICKER_W);
            let picking = self.editor.pick() == Some(Pick::WhiteBalance);
            let enabled = self.editor.crop().is_none();
            if icon_button(ui, Icon::Eyedropper, &tip, picking, enabled).clicked() {
                self.set_pick(if picking {
                    None
                } else {
                    Some(Pick::WhiteBalance)
                });
            }
        });
    }

    fn adjust_sections(&mut self, ui: &mut egui::Ui, s: &mut Settings) {
        // What each section resets to: this frame's defaults.
        let mut reference = s.clone();
        if let Some(i) = self.editor_index() {
            self.reset_edits(i, &mut reference);
        }
        let r = &reference;
        self.basic_section_ui(ui, s, r);
        self.colour_section_ui(ui, s, r);
        self.finishing_section_ui(ui, s, r);
    }
}
