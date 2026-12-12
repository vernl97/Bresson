//! Destination picker and output-path preview.

use std::path::{Path, PathBuf};

use eframe::egui;

use crate::app::{picker, widgets};
use crate::engine::settings::{ExportSettings, FilmMetadata, Placement};

pub(super) fn export_destination_ui(
    ui: &mut egui::Ui,
    ex: &mut ExportSettings,
    custom_dir: Option<&PathBuf>,
    scan_dir: &Path,
    first: (&Path, &FilmMetadata),
) -> (bool, Option<PathBuf>) {
    let mut save = false;
    let mut picked_dir = None;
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
                        .selectable_label(!custom && ex.placement == p, dest_name(false, p))
                        .clicked()
                    {
                        ex.placement = p;
                        picked_dir = Some(PathBuf::new());
                        save = true;
                    }
                }
                if ui.selectable_label(custom, "Custom folder…").clicked() {
                    let start = custom_dir
                        .cloned()
                        .unwrap_or_else(|| scan_dir.to_path_buf());
                    if let Some(picked) = picker::pick_folder(Some(&start), Some("Choose")) {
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
    shown.output_dir = custom_dir.cloned();
    let dest = crate::engine::export::output_path(
        first.0,
        &shown,
        &crate::engine::export::NameCtx {
            n: 1,
            meta: first.1,
        },
    );
    let dest = dest.parent().unwrap_or(scan_dir).display().to_string();
    ui.horizontal(|ui| {
        ui.add_space(widgets::FORM_LABEL_W + 11.0);
        widgets::path_label(ui, &dest);
    });
    (save, picked_dir)
}
