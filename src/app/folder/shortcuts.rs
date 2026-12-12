//! Folder View keyboard shortcuts.

use eframe::egui;

use super::super::NlpApp;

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
            self.history_step(undo);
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
            } else if !self.frames.is_empty() {
                if self.selected.is_empty()
                    && let Some(&first) = self.shown_frames().first()
                {
                    self.selected.insert(first);
                    self.anchor = Some(first);
                    self.active = Some(first);
                }
                if self.active.is_none_or(|a| !self.selected.contains(&a)) {
                    self.active = self.selected.first().copied();
                }
                self.grid.quick_look = self.active.is_some();
            }
        }
        if let Some(flag) = Self::flag_key(ctx) {
            self.flag_selection(flag);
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
            self.rotate_frames(&self.sel_vec(), cw);
        }
        if all {
            self.selected = self.shown_frames().into_iter().collect();
        }
        self.grid_arrows(ctx);
        if none {
            if self.grid.quick_look {
                self.grid.quick_look = false;
            } else {
                self.selected.clear();
            }
        }
        if enter {
            let lead = self
                .active
                .filter(|a| self.selected.contains(a))
                .or(self.selected.first().copied());
            if let Some(i) = lead {
                self.grid.quick_look = false;
                self.open_editor(i);
            }
        }
        if copy {
            self.copy_settings();
        }
        if paste {
            self.paste_settings();
        }
        if export {
            self.open_export_dialog(self.export_scope());
        }
    }
}
