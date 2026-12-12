//! Collapsible "Size, file name and presets" section.

use std::path::Path;

use eframe::egui;

use crate::app::widgets;
use crate::app::widgets::theme;
use crate::engine::settings::{ExportPreset, ExportSettings, FilmMetadata};

pub(super) fn export_advanced_section(
    ui: &mut egui::Ui,
    ex: &mut ExportSettings,
    custom_presets: &mut Vec<ExportPreset>,
    preset_draft: &mut Option<String>,
    first: (&Path, &FilmMetadata),
    count: usize,
) -> bool {
    if !widgets::form_disclosure(ui, "Size, file name and presets", false) {
        return false;
    }
    let mut save = false;
    let builtin = ExportPreset::builtin();
    let n_builtin = builtin.len();
    let presets: Vec<ExportPreset> = builtin
        .into_iter()
        .chain(custom_presets.iter().cloned())
        .collect();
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
        match (preset_draft.as_ref(), current) {
            (Some(_), _) => {}
            (None, Some(k)) if k >= n_builtin => {
                if ui.add(widgets::ghost("Delete")).clicked() {
                    custom_presets.remove(k - n_builtin);
                    save = true;
                }
            }
            (None, _) => {
                if ui.add(widgets::ghost("Save as…")).clicked() {
                    *preset_draft = Some(String::new());
                }
            }
        }
    });
    let mut close_draft = false;
    if let Some(draft) = preset_draft.as_mut() {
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
                || (ok && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                let p = ExportPreset::new(&name, ex);
                match custom_presets.iter_mut().find(|q| q.name == p.name) {
                    Some(q) => *q = p,
                    None => custom_presets.push(p),
                }
                close_draft = true;
                save = true;
            } else if ui.add(widgets::ghost("Cancel")).clicked() {
                close_draft = true;
            }
        });
    }
    if close_draft {
        *preset_draft = None;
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
        first.0,
        ex,
        &crate::engine::export::NameCtx {
            n: 1,
            meta: first.1,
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
    save
}
