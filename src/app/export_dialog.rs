//! Export settings modal dialog.

use std::path::{Path, PathBuf};

use eframe::egui;

use super::{NlpApp, View, picker, widgets};
use crate::engine::settings::{ExportFormat, ExportPreset, OutputSpace, Placement};

impl NlpApp {
    pub fn export_dialog(&mut self, ctx: &egui::Context) {
        use widgets::theme;
        let Some(targets) = self.export_targets.clone() else {
            return;
        };
        if targets.is_empty() {
            self.export_targets = None;
            return;
        }

        let scan_dir = targets
            .first()
            .and_then(|&idx| self.frames.get(idx))
            .and_then(|f| f.path.parent())
            .map(Path::to_path_buf)
            .or_else(|| self.folder.clone())
            .unwrap_or_else(|| PathBuf::from("."));
        // A custom folder: the roll's own, else the last one chosen.
        let custom_dir = self
            .roll_export_dir()
            .or_else(|| self.defaults.export.output_dir.clone())
            .filter(|d| !d.as_os_str().is_empty() && d.exists());

        let mut go = false;
        let mut should_close = false;
        let mut picked_dir: Option<PathBuf> = None;
        let mut save = false;
        let count = targets.len();
        let skipped = if matches!(self.view, View::Folder) {
            self.rejects_skipped()
        } else {
            0
        };
        // The first target, for the file name preview.
        let first = &self.frames[targets[0]];
        let (first_path, first_meta) = (first.path.clone(), first.sc.metadata.clone());
        let builtin = ExportPreset::builtin();
        let n_builtin = builtin.len();
        let presets: Vec<ExportPreset> = builtin
            .into_iter()
            .chain(self.defaults.export_presets.iter().cloned())
            .collect();

        let r = widgets::modal(ctx, "export_modal", 420.0, |ui| {
                let title = if count == 1 {
                    "Export 1 image".to_string()
                } else {
                    format!("Export {count} images")
                };
                ui.label(
                    egui::RichText::new(title)
                        .font(theme::medium(16.0))
                        .color(theme::TEXT),
                );
                if skipped > 0 {
                    ui.label(
                        egui::RichText::new(format!(
                            "{skipped} rejected frame{} left out. Select a frame to export it anyway.",
                            if skipped == 1 { "" } else { "s" }
                        ))
                        .small()
                        .color(theme::MUTED),
                    );
                }
                ui.add_space(16.0);

                let ex = &mut self.defaults.export;
                widgets::form(ui, |ui| {
                {
                    save |= widgets::fl_combo(
                        ui,
                        "Format",
                        &mut ex.format,
                        ExportFormat::ALL,
                        ExportFormat::label,
                        "",
                    );
                    save |= widgets::fl_combo(
                        ui,
                        "Colour space",
                        &mut ex.space,
                        OutputSpace::ALL,
                        OutputSpace::label,
                        "",
                    );
                }

                if ex.format == ExportFormat::Jpeg {
                    ui.add_space(6.0);
                    save |= widgets::Slider::u8("Quality", &mut ex.jpeg_quality, 1..=100)
                        .default(95)
                        .origin(0.0)
                        .tip("JPEG compression quality (1-100)")
                        .show(ui);
                    ui.add_space(6.0);
                    save |= widgets::checkbox(ui, &mut ex.hdr, "HDR (gain map)")
                        .on_hover_text(
                            "Up to two stops of extra highlight on HDR screens; \
                             other viewers show the standard image",
                        )
                        .changed();
                }

                ui.add_space(6.0);
                save |= widgets::fl_combo(
                    ui,
                    "Sharpening",
                    &mut ex.sharpening,
                    crate::engine::settings::Sharpening::ALL,
                    crate::engine::settings::Sharpening::label,
                    "Applied to the exported file only. Leave As Set uses the frame's own setting.",
                );
                });

                ui.add_space(8.0);
                let dest_name = |custom: bool, p: Placement| match (custom, p) {
                    (true, _) => "Custom folder",
                    (false, Placement::Subfolder) => "Subfolder next to the scans",
                    (false, Placement::SameFolder) => "Next to the scans",
                };
                let custom = custom_dir.is_some();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    widgets::form_label(ui, "Destination", "");
                    ui.spacing_mut().item_spacing.x = 8.0;
                    widgets::combo("export_dest")
                        .width(if !custom && ex.placement == Placement::Subfolder {
                            220.0
                        } else {
                            ui.available_width() - 4.0
                        })
                        .selected_text(dest_name(custom, ex.placement))
                        .show_ui(ui, |ui| {
                            for p in [Placement::Subfolder, Placement::SameFolder] {
                                if ui
                                    .selectable_label(
                                        !custom && ex.placement == p,
                                        dest_name(false, p),
                                    )
                                    .clicked()
                                {
                                    ex.placement = p;
                                    picked_dir = Some(PathBuf::new());
                                    save = true;
                                }
                            }
                            if ui.selectable_label(custom, "Custom folder…").clicked() {
                                let start = custom_dir.clone().unwrap_or_else(|| scan_dir.clone());
                                if let Some(picked) =
                                    picker::pick_folder(Some(&start), Some("Choose"))
                                {
                                    picked_dir = Some(picked);
                                }
                            }
                        });
                    if !custom && ex.placement == Placement::Subfolder {
                        save |= ui
                            .add(
                                egui::TextEdit::singleline(&mut ex.subfolder)
                                    .hint_text("Positives")
                                    .desired_width(ui.available_width() - 4.0),
                            )
                            .on_hover_text("Subfolder name")
                            .changed();
                    }
                });
                let mut shown = ex.clone();
                shown.output_dir = custom_dir.clone();
                let dest = crate::engine::export::output_path(
                    &first_path,
                    &shown,
                    &crate::engine::export::NameCtx {
                        n: 1,
                        meta: &first_meta,
                    },
                );
                let dest = dest.parent().unwrap_or(&scan_dir).display().to_string();
                ui.horizontal(|ui| {
                    ui.add_space(widgets::FORM_LABEL_W + 11.0);
                    widgets::path_label(ui, &dest);
                });

                ui.add_space(10.0);
                if widgets::form_disclosure(ui, "Size, file name and presets", false) {
                    let current = presets.iter().position(|p| p.matches(ex));
                    ui.label(egui::RichText::new("Preset").small().color(theme::MUTED));
                    ui.horizontal(|ui| {
                        widgets::combo("export_preset")
                            .width(ui.available_width() - 120.0)
                            .selected_text(
                                current
                                    .map(|k| presets[k].name.as_str())
                                    .unwrap_or("Custom"),
                            )
                            .show_ui(ui, |ui| {
                                for (k, p) in presets.iter().enumerate() {
                                    if k == n_builtin {
                                        ui.separator();
                                    }
                                    if ui.selectable_label(current == Some(k), &p.name).clicked() {
                                        p.apply_to(ex);
                                        save = true;
                                    }
                                }
                            });
                        match (&mut self.preset_draft, current) {
                            (Some(_), _) => {}
                            (None, Some(k)) if k >= n_builtin => {
                                if ui.add(widgets::ghost("Delete")).clicked() {
                                    self.defaults.export_presets.remove(k - n_builtin);
                                    save = true;
                                }
                            }
                            (None, _) => {
                                if ui.add(widgets::ghost("Save as…")).clicked() {
                                    self.preset_draft = Some(String::new());
                                }
                            }
                        }
                    });
                    let mut close_draft = false;
                    if let Some(draft) = &mut self.preset_draft {
                        ui.horizontal(|ui| {
                            let r = ui.add(
                                egui::TextEdit::singleline(draft)
                                    .hint_text("Preset name")
                                    .desired_width(ui.available_width() - 150.0),
                            );
                            if draft.is_empty() && !r.has_focus() {
                                r.request_focus();
                            }
                            let name = draft.trim().to_string();
                            let ok = !name.is_empty();
                            if ui.add_enabled(ok, widgets::primary("Save")).clicked()
                                || (ok
                                    && r.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            {
                                let p = ExportPreset::new(&name, ex);
                                let list = &mut self.defaults.export_presets;
                                match list.iter_mut().find(|q| q.name == p.name) {
                                    Some(q) => *q = p,
                                    None => list.push(p),
                                }
                                close_draft = true;
                                save = true;
                            } else if ui.add(widgets::ghost("Cancel")).clicked() {
                                close_draft = true;
                            }
                        });
                    }
                    if close_draft {
                        self.preset_draft = None;
                    }
                    ui.add_space(6.0);
                    ui.columns(2, |cols| {
                        let ui = &mut cols[0];
                        ui.label(egui::RichText::new("Size").small().color(theme::MUTED));
                        let size_name = |v: u32| match v {
                            0 => "Full size".to_string(),
                            3000 => "3000 px (lab M)".to_string(),
                            6000 => "6000 px (lab L)".to_string(),
                            v => format!("{v} px"),
                        };
                        widgets::combo("export_size")
                            .width(ui.available_width() - 4.0)
                            .selected_text(size_name(ex.long_edge))
                            .show_ui(ui, |ui| {
                                for v in [0, 2000, 3000, 4500, 6000] {
                                    if ui
                                        .selectable_label(ex.long_edge == v, size_name(v))
                                        .clicked()
                                    {
                                        ex.long_edge = v;
                                        save = true;
                                    }
                                }
                            })
                            .response
                            .on_hover_text("Long edge of the exported image");
                        let ui = &mut cols[1];
                        ui.label(egui::RichText::new("File name").small().color(theme::MUTED));
                        save |= ui
                            .add(
                                egui::TextEdit::singleline(&mut ex.name_template)
                                    .desired_width(ui.available_width() - 4.0),
                            )
                            .changed();
                    });
                    // Click a token to add it to the file name.
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                        for (tok, tip) in [
                            ("{name}", "Source file name"),
                            ("{suffix}", "The suffix, e.g. -positive"),
                            ("{n:03}", "Position in the export: 001, 002, …"),
                            ("{stock}", "Film stock"),
                            ("{iso}", "Film ISO"),
                            ("{date}", "Scan date"),
                        ] {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(tok)
                                            .small()
                                            .monospace()
                                            .color(theme::MUTED),
                                    )
                                    .corner_radius(8.0),
                                )
                                .on_hover_text(tip)
                                .clicked()
                            {
                                ex.name_template.push_str(tok);
                                save = true;
                            }
                        }
                    });
                    let preview = crate::engine::export::file_name(
                        &first_path,
                        ex,
                        &crate::engine::export::NameCtx {
                            n: 1,
                            meta: &first_meta,
                        },
                    );
                    ui.label(
                        egui::RichText::new(if count > 1 {
                            format!("{preview}, …")
                        } else {
                            preview
                        })
                        .small()
                        .color(theme::FAINT),
                    );
                }

                ui.add_space(22.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(widgets::primary("Export").min_size(egui::vec2(96.0, 30.0)))
                        .clicked()
                        || (!ui.ctx().egui_wants_keyboard_input()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        go = true;
                    }
                    if ui
                        .add(widgets::ghost("Cancel").min_size(egui::vec2(80.0, 30.0)))
                        .clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        should_close = true;
                    }
                });
            });

        if save {
            let _ = crate::engine::sidecar::save_defaults(&self.defaults);
        }
        // An empty path clears the custom folder.
        if let Some(picked) = picked_dir {
            let dir = (!picked.as_os_str().is_empty()).then_some(picked);
            self.set_export_dir(dir);
        }

        if r.should_close() || should_close || go {
            self.preset_draft = None;
        }
        if r.should_close() || should_close {
            self.export_targets = None;
        }

        if go {
            self.export_targets = None;

            let mut ex = self.defaults.export.clone();
            ex.output_dir = custom_dir;

            for &t in &targets {
                self.save_frame(t);
            }
            self.export_with_settings(targets, ex);
        }
    }
}
