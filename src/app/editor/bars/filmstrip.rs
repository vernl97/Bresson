//! The filmstrip under the canvas: one square cell per frame.

use eframe::egui::{self, vec2};

use crate::app::NlpApp;
use crate::app::widgets::{self, theme};
use crate::engine::sidecar::Flag;

impl NlpApp {
    /// Thumbnails of every frame; a click opens that frame.
    pub(crate) fn filmstrip(&mut self, ui: &mut egui::Ui, i: usize) {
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
}
