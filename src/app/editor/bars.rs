//! Editor top bar, bottom view bar, and filmstrip.

use eframe::egui::{self, RichText, Sense, vec2};

use super::HistView;
use super::canvas::ZoomReq;
use crate::app::NlpApp;
use crate::app::widgets::{self, Icon, icon_button, icon_button_tinted, theme};
use crate::engine::settings::*;
use crate::engine::sidecar::Flag;

impl NlpApp {
    /// The strip under the canvas: compare and flags on the left, zoom on the
    /// right. The frame counter lives in the top bar; arrow keys and the
    /// filmstrip cover navigation.
    pub(super) fn view_bar(&mut self, ui: &mut egui::Ui, i: usize) {
        #[derive(Clone, Copy, PartialEq)]
        enum Preset {
            Fit,
            One,
            Other,
        }
        let full = self.full_scale();
        let preset = match self.editor.zoom {
            None => Preset::Fit,
            Some(z) if (z / full - 1.0).abs() < 0.01 => Preset::One,
            Some(_) => Preset::Other,
        };
        ui.horizontal_centered(|ui| {
            let toggle = |ui: &mut egui::Ui, label: &str, on: bool, tip: &str| {
                let g = ui.painter().layout_no_wrap(
                    label.to_string(),
                    theme::medium(11.5),
                    theme::TEXT,
                );
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(g.size().x + 16.0, 28.0), egui::Sense::click());
                if on {
                    ui.painter().rect_filled(rect, 5.0, theme::HOVER);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 5.0, theme::SURFACE);
                }
                let col = if on || resp.hovered() {
                    theme::TEXT
                } else {
                    theme::MUTED
                };
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    theme::medium(11.5),
                    col,
                );
                resp.on_hover_text(tip)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            };
            ui.spacing_mut().item_spacing.x = 2.0;
            let ib = |ui: &mut egui::Ui, icon: Icon, tip: &str, on: bool| {
                icon_button(ui, icon, tip, on, true).clicked()
            };
            // A thin vertical rule between groups of buttons.
            let divider = |ui: &mut egui::Ui| {
                ui.add_space(6.0);
                let (rect, _) = ui.allocate_exact_size(vec2(1.0, 16.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 0.0, theme::TRACK);
                ui.add_space(6.0);
            };
            if ib(
                ui,
                Icon::Before,
                "Before: the photo without slider edits (B)",
                self.editor.before,
            ) {
                self.editor.before = !self.editor.before;
                self.editor.split = false;
                self.editor.preview.dirty = true;
            }
            if ib(
                ui,
                Icon::Split,
                "Before | after side by side (Shift+B)",
                self.editor.split,
            ) {
                self.editor.split = !self.editor.split;
                self.editor.before = false;
                self.editor.preview.dirty = true;
            }
            divider(ui);
            // Flags: a click sets, a second click clears (P / X / U).
            let flag = self.frames[i].sc.flag;
            for (f, icon, tip) in [
                (Flag::Pick, Icon::Flag, "Pick (P)"),
                (Flag::Reject, Icon::Reject, "Reject (X)"),
            ] {
                let on = flag == f;
                let tint = match f {
                    Flag::Pick => theme::OK,
                    _ => theme::ERR,
                };
                if icon_button_tinted(ui, icon, tip, on, true, on.then_some(tint)).clicked() {
                    self.set_flag(&[i], if on { Flag::None } else { f });
                }
            }
            divider(ui);
            // Quarter turns, applied at once. Inside Crop & straighten they are pending.
            let cmd = egui::Modifiers::COMMAND;
            let key = |k| widgets::shortcut(ui.ctx(), cmd, k);
            let left = format!("Rotate left ({})", key(egui::Key::OpenBracket));
            let right = format!("Rotate right ({})", key(egui::Key::CloseBracket));
            if ib(ui, Icon::RotateLeft, &left, false) {
                self.rotate_frames(&[i], false);
            }
            if ib(ui, Icon::RotateRight, &right, false) {
                self.rotate_frames(&[i], true);
            }
            // Zoom presets in the same button style, right-aligned (laid out
            // right to left, so listed from the last).
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let presets = [
                    (Preset::One, "100%", "Zoom to 100 %"),
                    (Preset::Fit, "Fit", "Fit the whole picture"),
                ];
                for (pr, label, tip) in presets {
                    if toggle(ui, label, preset == pr, tip) {
                        self.editor.zoom_req = Some(match pr {
                            Preset::Fit | Preset::Other => ZoomReq::Absolute(0.0),
                            Preset::One => ZoomReq::Absolute(full),
                        });
                    }
                }
                // The level itself, left of the presets so they stay put.
                if preset == Preset::Other
                    && let Some(z) = self.editor.zoom
                {
                    let level = format!("{:.0}%", z / full * 100.0);
                    toggle(ui, &level, true, "Current zoom");
                }
            });
        });
    }

    /// Thumbnails of every frame; a click opens that frame.
    pub(super) fn filmstrip(&mut self, ui: &mut egui::Ui, i: usize) {
        // The panel's inner height: the thumbnails fill whatever the drag leaves.
        let h = ui.available_height();
        let mut open = None;
        let scroll_id = ui.id().with("filmstrip_scrolled_to");
        let scrolled_to: Option<usize> = ui.data(|d| d.get_temp(scroll_id));
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    // Square cells like Lightroom's filmstrip: number and flag on
                    // top, the picture centred in its own shape.
                    for (j, f) in self.frames.iter().enumerate() {
                        let (rect, resp) = ui.allocate_exact_size(vec2(h, h), egui::Sense::click());
                        if j == i && scrolled_to != Some(i) {
                            resp.scroll_to_me(Some(egui::Align::Center));
                        }
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let p = ui.painter();
                        let fill = if j == i {
                            theme::FILMSTRIP_ACTIVE
                        } else if resp.hovered() {
                            theme::HOVER
                        } else {
                            theme::SURFACE
                        };
                        p.rect_filled(rect, 0.0, fill);
                        let head = (h * 0.2).clamp(12.0, 18.0);
                        // Symmetric padding keeps the picture vertically centred in the cell.
                        let area = rect.shrink2(vec2(6.0, head));
                        if let Some(t) = &f.thumb {
                            let a = t.size_vec2().x / t.size_vec2().y;
                            let fit = vec2(
                                area.width().min(area.height() * a),
                                area.height().min(area.width() / a),
                            );
                            let img = egui::Rect::from_center_size(area.center(), fit);
                            p.rect_filled(
                                img.translate(vec2(1.0, 1.0)),
                                0.0,
                                egui::Color32::from_black_alpha(70),
                            );
                            egui::Image::new((t.id(), t.size_vec2())).paint_at(ui, img);
                            ui.painter().rect_stroke(
                                img,
                                0.0,
                                egui::Stroke::new(1.0, egui::Color32::BLACK),
                                egui::StrokeKind::Outside,
                            );
                        }
                        let p = ui.painter();
                        let num = p.layout_no_wrap(
                            format!("{}", j + 1),
                            theme::medium(11.0),
                            if j == i { theme::TEXT } else { theme::MUTED },
                        );
                        let nw = num.size().x;
                        p.galley(
                            rect.min + vec2(6.0, (head - num.size().y) / 2.0 + 1.0),
                            num,
                            theme::MUTED,
                        );
                        let mark = egui::Rect::from_min_size(
                            rect.min + vec2(6.0 + nw + 4.0, (head - 11.0) / 2.0 + 1.0),
                            vec2(11.0, 11.0),
                        );
                        match f.sc.flag {
                            Flag::Pick => crate::app::grid::paint_flag(p, mark, theme::OK, true),
                            Flag::Reject => {
                                widgets::paint_icon(p, mark, widgets::Icon::Reject, theme::ERR)
                            }
                            Flag::None => {}
                        }
                        if j == i {
                            ui.painter().rect_stroke(
                                rect,
                                0.0,
                                egui::Stroke::new(2.0, theme::ACCENT),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if resp.on_hover_text(&f.name).clicked() && j != i {
                            open = Some(j);
                        }
                    }
                });
            });
        ui.data_mut(|d| d.insert_temp(scroll_id, i));
        if let Some(j) = open {
            self.save_frame(i);
            self.selected.clear();
            self.selected.insert(j);
            self.open_editor(j);
        }
    }

    /// The frame's bar, built like the grid's: where you are on the left,
    /// what goes out of the roll in the far corner.
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui, i: usize, s: &mut Settings) {
        let ctx = ui.ctx().clone();
        let cropping = self.editor.crop().is_some();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let back_tip = if self.single_mode {
                "Close image (Esc)"
            } else {
                "Grid view (Esc)"
            };
            if widgets::bar_button(ui, Icon::Grid, back_tip, false, true, None).clicked() {
                self.leave_editor();
                return;
            }
            if !self.single_mode
                && let Some(roll) = self.roll_display_name()
            {
                let back = ui.scope(|ui| {
                    ui.set_max_width(220.0);
                    ui.add(
                        egui::Label::new(RichText::new(roll).color(theme::MUTED))
                            .truncate()
                            .sense(Sense::click()),
                    )
                    .on_hover_text("Back to the roll")
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                });
                if back.inner {
                    self.leave_editor();
                    return;
                }
                ui.label(RichText::new("/").color(theme::MUTED));
            }
            // The frame's place in the roll, as "03 / 12"; its filename follows, secondary.
            let n = self.frames.len();
            let counter = if n > 1 {
                format!("{:02} / {}", i + 1, n)
            } else {
                format!("{:02}", i + 1)
            };
            ui.label(RichText::new(counter).font(theme::medium(13.5)));
            let name = self.frames[i].name.clone();
            ui.scope(|ui| {
                ui.set_max_width(240.0);
                ui.add(
                    egui::Label::new(RichText::new(name).small().color(theme::MUTED)).truncate(),
                );
            });
            // The frame's own stock, else the one it inherits from the roll.
            let stock = Some(self.frames[i].sc.metadata.film_stock.clone())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    self.roll
                        .info
                        .as_ref()
                        .map(|r| r.metadata.film_stock.clone())
                        .filter(|s| !s.trim().is_empty())
                });
            ui.add_space(6.0);
            // The chip is always there: with no stock yet it invites one.
            let empty = stock.is_none();
            let label = stock.as_deref().unwrap_or("Add film stock");
            let tip = if empty {
                "Add a film stock · click for film & roll details"
            } else {
                "Film stock · click for film & roll details"
            };
            if widgets::dropdown_chip(ui, label, empty, !cropping, tip).clicked() && !cropping {
                self.editor.film_open = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Crop & straighten has its own Done and Cancel; nothing leaves meanwhile.
                if !cropping {
                    let tip = format!(
                        "Export a positive copy of this frame ({})",
                        widgets::shortcut(&ctx, egui::Modifiers::COMMAND, egui::Key::E)
                    );
                    if ui
                        .add(widgets::primary("Export").min_size(vec2(88.0, 0.0)))
                        .on_hover_text(tip)
                        .clicked()
                    {
                        self.open_export_dialog(vec![i]);
                    }
                    let more = icon_button(
                        ui,
                        Icon::More,
                        "Copy, paste, defaults and more",
                        false,
                        true,
                    );
                    egui::Popup::menu(&more).show(|ui| self.defaults_menu(ui, i, s));
                }
                if self.editor.is_loading() || self.jobs.busy() > 0 {
                    ui.add_space(8.0);
                    ui.add(egui::Spinner::new().size(14.0).color(theme::MUTED));
                }
            });
        });
    }

    /// The top bar's ⋯ menu: copy / paste, defaults, film details and unconvert.
    fn defaults_menu(&mut self, ui: &mut egui::Ui, i: usize, s: &mut Settings) {
        let ctx = ui.ctx().clone();
        let cmd = egui::Modifiers::COMMAND;
        let key = |m, k| RichText::new(widgets::shortcut(&ctx, m, k)).color(theme::MUTED);
        let paste = self.clipboard.is_some();
        if ui
            .add(egui::Button::new("Copy settings").shortcut_text(key(cmd, egui::Key::C)))
            .clicked()
        {
            self.copy_settings();
            ui.close();
        }
        if ui
            .add_enabled(
                paste,
                egui::Button::new("Paste settings").shortcut_text(key(cmd, egui::Key::V)),
            )
            .clicked()
        {
            self.paste_settings_to(vec![i]);
        }
        if ui
            .add_enabled(
                paste,
                egui::Button::new("Paste to every frame")
                    .shortcut_text(key(cmd | egui::Modifiers::SHIFT, egui::Key::V)),
            )
            .on_hover_text("Sync the copied edit to the whole roll")
            .clicked()
        {
            self.paste_settings_to((0..self.frames.len()).collect());
        }
        ui.separator();
        if ui
            .button("Save as default")
            .on_hover_text("New frames start with these settings")
            .clicked()
        {
            // Like the plugin's saved defaults, leave out the frame's
            // source, colour model and crosstalk.
            let mut d = s.clone();
            d.keep_frame_fields(&Settings {
                image_type: d.image_type,
                film_base: d.film_base,
                film_base_sample: d.film_base_sample,
                ..Settings::default()
            });
            self.defaults.settings = d;
            let _ = crate::engine::sidecar::save_defaults(&self.defaults);
            self.toast("Saved as default settings", false);
            ui.close();
        }
        if ui
            .button("Apply default")
            .on_hover_text("Replace this frame's edits with the saved default")
            .clicked()
        {
            let keep = s.clone();
            *s = self.defaults.settings.clone();
            s.keep_frame_fields(&keep);
            self.refresh_wb(i, s);
            ui.close();
        }
        ui.separator();
        if ui
            .button("Film & roll…")
            .on_hover_text("Film details for the EXIF, and roll analysis")
            .clicked()
        {
            self.editor.film_open = true;
            ui.close();
        }
        let curves = self.editor.hist_view == HistView::Curves;
        if ui
            .selectable_label(curves, "Show print curves")
            .on_hover_text("Plot the per-channel print curves in place of the histogram")
            .clicked()
        {
            self.editor.hist_view = if curves {
                HistView::Histogram
            } else {
                HistView::Curves
            };
            ui.close();
        }
        if ui
            .add(
                egui::Button::new("Keyboard shortcuts")
                    .shortcut_text(RichText::new("?").color(theme::MUTED)),
            )
            .clicked()
        {
            self.shortcuts_open = true;
            ui.close();
        }
        if self.frames[i].sc.is_converted()
            && ui
                .button("Re-convert…")
                .on_hover_text("Choose the conversion options and analyse this frame again")
                .clicked()
        {
            self.frames[i].sc.settings = s.clone();
            self.open_convert_dialog(vec![i], false);
            ui.close();
        }
        if self.frames[i].sc.is_converted()
            && ui
                .button("Unconvert")
                .on_hover_text("Discard the analysis for this frame")
                .clicked()
        {
            self.unconvert(&[i]);
            ui.close();
        }
    }
}
