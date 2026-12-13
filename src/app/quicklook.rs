//! The grid's two overlays: quick look (the selected frame large) and the
//! selection strip of actions. Methods on [`super::NlpApp`], kept next to
//! the grid in `grid.rs` but painted from here.

use eframe::egui::{self, Color32, Rect, RichText, Sense, pos2, vec2};

use super::NlpApp;
use super::grid::paint_flag;
use super::widgets::{self, Icon, theme};
use crate::engine::sidecar::Flag;
use crate::session::Action;

impl NlpApp {
    /// Space over the grid: the selected frame large, arrows to move, P / X / U
    /// to cull, Space or Esc to close.
    pub fn quick_look_ui(&mut self, ui: &mut egui::Ui) {
        if !self.grid.quick_look {
            return;
        }
        let Some(i) = self
            .session
            .active
            .filter(|i| *i < self.session.frames.len())
        else {
            self.grid.quick_look = false;
            return;
        };
        let ctx = ui.ctx().clone();
        // A render from the 1024 px proxy, redone when the frame or its edit changes.
        let f = &self.session.frames[i];
        let stale = self
            .textures
            .quick_look
            .as_ref()
            .is_none_or(|(p, s, _)| *p != f.path || *s != f.sc.settings);
        if stale && let Some(src) = f.proxy() {
            let img = crate::session::render_frame_preview(f, &src);
            let tex = ctx.load_texture(
                "quick-look",
                super::from_rendered_image(img),
                egui::TextureOptions::LINEAR,
            );
            self.textures.quick_look = Some((f.path.clone(), f.sc.settings.clone(), tex));
        }
        let f = &self.session.frames[i];
        let tex = match &self.textures.quick_look {
            Some((p, _, t)) if *p == f.path => Some(t.clone()),
            _ => self.textures.thumb(&f.path).cloned(),
        };
        let area = ui.max_rect();
        let flag = f.sc.flag;
        let title = format!("{:02}  {}", i + 1, f.name);
        let resp = egui::Area::new(egui::Id::new("quick_look"))
            .order(egui::Order::Foreground)
            .fixed_pos(area.min)
            .show(&ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(area.size(), Sense::click());
                let p = ui.painter();
                p.rect_filled(r, 0.0, Color32::from_black_alpha(235));
                let pic = r.shrink2(vec2(32.0, 56.0));
                if let Some(t) = tex {
                    let s = t.size_vec2();
                    let k = (pic.width() / s.x).min(pic.height() / s.y);
                    let rect = Rect::from_center_size(pic.center() - vec2(0.0, 8.0), s * k);
                    egui::Image::new((t.id(), s))
                        .corner_radius(2.0)
                        .paint_at(ui, rect);
                }
                let mut line = title.clone();
                match flag {
                    Flag::Pick => line.push_str("  ·  Picked"),
                    Flag::Reject => line.push_str("  ·  Rejected"),
                    Flag::None => {}
                }
                p.text(
                    pos2(r.center().x, r.bottom() - 40.0),
                    egui::Align2::CENTER_CENTER,
                    line,
                    theme::medium(13.0),
                    theme::TEXT,
                );
                let hint = "← → move · P pick · X reject · U unflag · Enter edit · Space close";
                p.text(
                    pos2(r.center().x, r.bottom() - 20.0),
                    egui::Align2::CENTER_CENTER,
                    hint,
                    egui::FontId::proportional(11.5),
                    theme::MUTED,
                );
                resp
            })
            .inner;
        if resp.clicked() {
            self.grid.quick_look = false;
        }
    }

    /// The selection's part of the status strip: its count and what you do
    /// frame by frame while culling. The rest is in the ⋯ menu and on right-click.
    pub fn selection_strip_ui(&mut self, ui: &mut egui::Ui) {
        let n = self.session.selected.len();
        let ctx = ui.ctx().clone();
        let sel = self.session.sel_vec();
        let cmd = egui::Modifiers::COMMAND;
        let key = |m, k| widgets::shortcut(&ctx, m, k);
        let all = |f: Flag| sel.iter().all(|&i| self.session.frames[i].sc.flag == f);
        let (picked, rejected) = (all(Flag::Pick), all(Flag::Reject));
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(
            RichText::new(format!("{n} selected"))
                .font(theme::medium(12.5))
                .color(theme::TEXT),
        );
        divider(ui);
        if bar_icon(
            ui,
            if picked { "Unflag (U)" } else { "Pick (P)" },
            picked,
            |p, r, c| paint_flag(p, r.shrink(7.0), if picked { theme::OK } else { c }, picked),
        )
        .clicked()
        {
            self.dispatch(Action::SetFlag {
                indices: sel.clone(),
                flag: if picked { Flag::None } else { Flag::Pick },
            });
        }
        if bar_icon(
            ui,
            if rejected { "Unflag (U)" } else { "Reject (X)" },
            rejected,
            |p, r, c| {
                let color = if rejected { theme::ERR } else { c };
                widgets::paint_icon(p, r.shrink(5.0), Icon::Reject, color)
            },
        )
        .clicked()
        {
            self.dispatch(Action::SetFlag {
                indices: sel.clone(),
                flag: if rejected { Flag::None } else { Flag::Reject },
            });
        }
        divider(ui);
        let left = format!("Rotate left ({})", key(cmd, egui::Key::OpenBracket));
        let right = format!("Rotate right ({})", key(cmd, egui::Key::CloseBracket));
        if bar_icon(ui, &left, false, |p, r, c| {
            widgets::paint_icon(p, r.shrink(5.0), Icon::RotateLeft, c)
        })
        .clicked()
        {
            self.dispatch(Action::RotateFrames {
                indices: sel.clone(),
                clockwise: false,
            });
        }
        if bar_icon(ui, &right, false, |p, r, c| {
            widgets::paint_icon(p, r.shrink(5.0), Icon::RotateRight, c)
        })
        .clicked()
        {
            self.dispatch(Action::RotateFrames {
                indices: sel.clone(),
                clockwise: true,
            });
        }
        divider(ui);
        if ui
            .add(egui::Button::new(RichText::new("Deselect").color(theme::MUTED)).frame(false))
            .on_hover_text("Clear the selection (Esc)")
            .clicked()
        {
            self.dispatch(Action::ClearSelection);
        }
        divider(ui);
        ui.label(
            RichText::new(format!(
                "Space to preview · {} {} to rotate",
                key(cmd, egui::Key::OpenBracket),
                key(cmd, egui::Key::CloseBracket),
            ))
            .small()
            .color(theme::MUTED),
        );
    }
}

/// Square icon button for the selection strip; `on` shows it pressed.
fn bar_icon(
    ui: &mut egui::Ui,
    tip: &str,
    on: bool,
    paint: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
    let hot = resp.hovered();
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 6.0, theme::PRESSED);
    } else if hot {
        p.rect_filled(rect, 6.0, theme::HOVER);
    }
    paint(p, rect, if hot || on { theme::TEXT } else { theme::MUTED });
    resp.on_hover_text(tip)
}

/// Thin vertical rule between groups of the selection strip.
fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 18.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        egui::Stroke::new(1.0, Color32::from_white_alpha(18)),
    );
}
