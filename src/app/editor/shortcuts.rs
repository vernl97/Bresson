//! Keyboard shortcuts for the single-frame editor.

use eframe::egui;

use super::canvas::ZoomReq;
use super::{Pick, Tool, crop::Level};
use crate::app::NlpApp;
use crate::session::Action;

impl NlpApp {
    /// Returns true when the view changed and drawing should stop.
    pub(super) fn editor_shortcuts(&mut self, ctx: &egui::Context, i: usize) -> bool {
        if ctx.egui_wants_keyboard_input() || self.modal_open() {
            return false;
        }
        self.handle_edit_shortcuts(ctx, i);
        self.handle_view_shortcuts(ctx, i);
        self.handle_tool_shortcuts(ctx, i)
    }

    fn handle_edit_shortcuts(&mut self, ctx: &egui::Context, i: usize) {
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        let (undo, redo, copy, paste, sync, rot_left, rot_right, flip, export) = ctx.input(|inp| {
            let cmd = inp.modifiers.command;
            let shift = inp.modifiers.shift;
            (
                cmd && !shift && inp.key_pressed(egui::Key::Z),
                (cmd && shift && inp.key_pressed(egui::Key::Z))
                    || (cmd && !mac && inp.key_pressed(egui::Key::Y)),
                cmd && inp.key_pressed(egui::Key::C),
                cmd && !shift && inp.key_pressed(egui::Key::V),
                cmd && shift && inp.key_pressed(egui::Key::V),
                cmd && inp.key_pressed(egui::Key::OpenBracket),
                cmd && inp.key_pressed(egui::Key::CloseBracket),
                !cmd && inp.key_pressed(egui::Key::H),
                cmd && !shift && inp.key_pressed(egui::Key::E),
            )
        });
        if copy {
            self.dispatch(Action::CopySettings);
        }
        if paste {
            self.dispatch(Action::PasteSettingsTo { indices: vec![i] });
        }
        if sync {
            self.dispatch(Action::PasteSettingsTo {
                indices: (0..self.session.frames.len()).collect(),
            });
        }
        if (rot_left || rot_right || flip) && self.editor.crop().is_some() {
            self.crop_transform(if flip { None } else { Some(rot_right) });
        } else if rot_left || rot_right || flip {
            if flip {
                self.dispatch(Action::FlipFrameHorizontal { index: i });
            } else if rot_right {
                self.dispatch(Action::RotateFrame {
                    index: i,
                    clockwise: true,
                });
            } else {
                self.dispatch(Action::RotateFrame {
                    index: i,
                    clockwise: false,
                });
            }
            self.editor.preview.engine.dirty = true;
        }
        if export {
            self.dispatch(Action::OpenExportDialog { targets: vec![i] });
        }
        if let Some(flag) = Self::flag_key(ctx) {
            self.dispatch(Action::FlagFrame { index: i, flag });
        }
        let path = self.session.frames[i].path.clone();
        if undo {
            self.dispatch(Action::UndoFrame { path: path.clone() });
        }
        if redo {
            self.dispatch(Action::RedoFrame { path });
        }
    }

    fn handle_view_shortcuts(&mut self, ctx: &egui::Context, _i: usize) {
        let (b, shift_b, j, strip, info, plus, minus) = ctx.input(|inp| {
            let cmd = inp.modifiers.command;
            let shift = inp.modifiers.shift;
            (
                inp.key_pressed(egui::Key::B) && !shift,
                inp.key_pressed(egui::Key::B) && shift,
                inp.key_pressed(egui::Key::J) && !cmd,
                !cmd && inp.key_pressed(egui::Key::F),
                !cmd && inp.key_pressed(egui::Key::I),
                inp.key_pressed(egui::Key::Plus) || inp.key_pressed(egui::Key::Equals),
                inp.key_pressed(egui::Key::Minus),
            )
        });
        if strip {
            self.editor.filmstrip = !self.editor.filmstrip;
        }
        if info {
            self.editor.info = !self.editor.info;
        }
        if b {
            self.editor.before = !self.editor.before;
            self.editor.split = false;
            self.editor.preview.engine.dirty = true;
        }
        if shift_b {
            self.editor.split = !self.editor.split;
            self.editor.before = false;
            self.editor.preview.engine.dirty = true;
        }
        if j {
            self.editor.clip_view = !self.editor.clip_view;
            self.editor.preview.engine.dirty = true;
        }
        if plus {
            self.editor.zoom_req = Some(ZoomReq::Factor(1.5));
        }
        if minus {
            self.editor.zoom_req = Some(ZoomReq::Factor(1.0 / 1.5));
        }
    }

    fn handle_tool_shortcuts(&mut self, ctx: &egui::Context, i: usize) -> bool {
        let (left, right, esc, w, enter, c, q, kk, o, smaller, larger, delete) = ctx.input(|inp| {
            let cmd = inp.modifiers.command;
            (
                inp.key_pressed(egui::Key::ArrowLeft),
                inp.key_pressed(egui::Key::ArrowRight),
                inp.key_pressed(egui::Key::Escape),
                inp.key_pressed(egui::Key::W),
                inp.key_pressed(egui::Key::Enter),
                inp.key_pressed(egui::Key::C) && !cmd,
                !cmd && inp.key_pressed(egui::Key::Q),
                !cmd && inp.key_pressed(egui::Key::K),
                !cmd && inp.key_pressed(egui::Key::O),
                !cmd && inp.key_pressed(egui::Key::OpenBracket),
                !cmd && inp.key_pressed(egui::Key::CloseBracket),
                inp.key_pressed(egui::Key::Delete) || inp.key_pressed(egui::Key::Backspace),
            )
        });
        if c {
            if self.editor.crop().is_some() {
                self.apply_crop(i);
            } else {
                self.enter_crop(i);
            }
        }
        if enter && self.editor.crop().is_some() {
            self.apply_crop(i);
        } else if enter && (self.editor.heal().is_some() || self.editor.burn().is_some()) {
            self.editor.close_tool();
        }
        if q {
            self.toggle_heal(i);
        }
        if kk {
            self.toggle_burn(i);
        }
        if self.editor.burn().is_some() {
            if smaller || larger {
                self.step_burn_size(larger);
            }
            if o && let Some(b) = self.editor.burn_mut() {
                b.overlay = !b.overlay;
            }
        }
        if self.editor.heal().is_some() {
            if smaller || larger {
                self.step_heal_size(i, larger);
            }
            if delete {
                self.delete_heal_spot(i);
            }
        }
        if w {
            self.set_pick(if self.editor.pick() == Some(Pick::WhiteBalance) {
                None
            } else {
                Some(Pick::WhiteBalance)
            });
        }
        if esc {
            if let Some(c) = self.editor.crop_mut().filter(|c| c.level.on()) {
                c.level = Level::Off;
            } else if self.editor.crop().is_some() {
                self.cancel_crop();
            } else if !matches!(self.editor.tool, Tool::None) {
                self.editor.close_tool();
            } else {
                self.dispatch(Action::LeaveEditor);
                return true;
            }
        }
        if left && self.editor.crop().is_none() {
            self.dispatch(Action::GotoFrame {
                current: i,
                delta: -1,
            });
            return true;
        }
        if right && self.editor.crop().is_none() {
            self.dispatch(Action::GotoFrame {
                current: i,
                delta: 1,
            });
            return true;
        }
        false
    }
}
