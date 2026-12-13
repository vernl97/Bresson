//! Folder View keyboard shortcuts.

use eframe::egui;

use super::super::NlpApp;
use crate::session::Action;

impl NlpApp {
    pub(super) fn folder_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.modal_open() {
            return;
        }
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        let (undo, redo) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                cmd && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                (cmd && i.modifiers.shift && i.key_pressed(egui::Key::Z))
                    || (cmd && !mac && i.key_pressed(egui::Key::Y)),
            )
        });
        if undo || redo {
            self.dispatch(if undo { Action::Undo } else { Action::Redo });
        }
        let (all, none, enter, copy, paste, export, space) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::A),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Enter),
                i.modifiers.command && i.key_pressed(egui::Key::C),
                i.modifiers.command && i.key_pressed(egui::Key::V),
                i.modifiers.command && i.key_pressed(egui::Key::E),
                !i.modifiers.any() && i.key_pressed(egui::Key::Space),
            )
        });
        if space {
            if self.grid.quick_look {
                self.grid.quick_look = false;
            } else if !self.session.frames.is_empty() {
                if self.session.selected.is_empty()
                    && let Some(&first) = self.session.shown_frames().first()
                {
                    self.session.selected.insert(first);
                    self.session.anchor = Some(first);
                    self.session.active = Some(first);
                }
                if self
                    .session
                    .active
                    .is_none_or(|a| !self.session.selected.contains(&a))
                {
                    self.session.active = self.session.selected.first().copied();
                }
                self.grid.quick_look = self.session.active.is_some();
            }
        }
        if let Some(flag) = Self::flag_key(ctx) {
            self.dispatch(Action::FlagSelection { flag });
        }
        let rotate = ctx.input(|i| {
            let cmd = i.modifiers.command;
            if cmd && i.key_pressed(egui::Key::OpenBracket) {
                Some(false)
            } else if cmd && i.key_pressed(egui::Key::CloseBracket) {
                Some(true)
            } else {
                None
            }
        });
        if let Some(cw) = rotate {
            self.dispatch(Action::RotateFrames {
                indices: self.session.sel_vec(),
                clockwise: cw,
            });
        }
        if all {
            self.dispatch(Action::SelectAllShown);
        }
        self.grid_arrows(ctx);
        if none {
            if self.grid.quick_look {
                self.grid.quick_look = false;
            } else {
                self.dispatch(Action::ClearSelection);
            }
        }
        if enter && let Some(i) = self.session.lead_selected() {
            self.grid.quick_look = false;
            self.open_editor(i);
        }
        if copy {
            self.dispatch(Action::CopySettings);
        }
        if paste {
            self.dispatch(Action::PasteSettings);
        }
        if export {
            self.dispatch(Action::OpenExportDialog {
                targets: self.session.export_scope(),
            });
        }
    }
}
