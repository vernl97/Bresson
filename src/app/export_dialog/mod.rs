//! Export settings modal dialog.

use std::path::{Path, PathBuf};

use eframe::egui;

use super::{NlpApp, View, widgets};
use crate::session::Action;
use widgets::theme;

mod advanced;
mod destination;
mod fields;

use advanced::export_advanced_section;
use destination::export_destination_ui;
use fields::{export_footer_buttons, export_format_fields};

impl NlpApp {
    pub fn export_dialog(&mut self, ctx: &egui::Context) {
        let Some(targets) = self.session.export_targets.clone() else {
            return;
        };
        if targets.is_empty() {
            self.session.export_targets = None;
            return;
        }

        let scan_dir = targets
            .first()
            .and_then(|&idx| self.session.frames.get(idx))
            .and_then(|f| f.path.parent())
            .map(Path::to_path_buf)
            .or_else(|| self.session.folder.clone())
            .unwrap_or_else(|| PathBuf::from("."));
        // A custom folder: the roll's own, else the last one chosen.
        let custom_dir = self
            .session
            .roll_export_dir()
            .or_else(|| self.session.defaults.export.output_dir.clone())
            .filter(|d| !d.as_os_str().is_empty() && d.exists());

        let mut go = false;
        let mut should_close = false;
        let mut picked_dir: Option<PathBuf> = None;
        let mut save = false;
        let count = targets.len();
        let skipped = if matches!(self.session.view, View::Folder) {
            self.session.rejects_skipped()
        } else {
            0
        };
        // The first target, for the file name preview.
        let first = &self.session.frames[targets[0]];
        let (first_path, first_meta) = (first.path.clone(), first.sc.metadata.clone());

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

            let ex = &mut self.session.defaults.export;
            let custom_presets = &mut self.session.defaults.export_presets;
            let preset_draft = &mut self.preset_draft;
            let first_ref = (first_path.as_path(), &first_meta);

            save |= export_format_fields(ui, ex);
            ui.add_space(8.0);
            let (dest_saved, picked) =
                export_destination_ui(ui, ex, custom_dir.as_ref(), &scan_dir, first_ref);
            save |= dest_saved;
            if picked.is_some() {
                picked_dir = picked;
            }
            ui.add_space(10.0);
            save |= export_advanced_section(ui, ex, custom_presets, preset_draft, first_ref, count);

            ui.add_space(22.0);
            let (clicked_go, clicked_cancel) = export_footer_buttons(ui);
            go = clicked_go;
            should_close = clicked_cancel;
        });

        if save {
            self.session.save_defaults();
        }
        // An empty path clears the custom folder.
        if let Some(picked) = picked_dir {
            let dir = (!picked.as_os_str().is_empty()).then_some(picked);
            self.dispatch(Action::SetExportDir { dir });
        }

        if r.should_close() || should_close || go {
            self.preset_draft = None;
        }
        if r.should_close() || should_close {
            self.session.export_targets = None;
        }

        if go {
            let mut ex = self.session.defaults.export.clone();
            ex.output_dir = custom_dir;

            self.dispatch(Action::ConfirmExport {
                targets,
                settings: ex,
            });
        }
    }
}
