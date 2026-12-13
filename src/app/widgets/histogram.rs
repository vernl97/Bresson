//! Histogram, print curve plot, and colour slider gradients.

use eframe::egui::{self, Color32, Rect, Sense, Ui};

use super::theme;

pub fn gradient_rect(ui: &Ui, rect: Rect, a: Color32, b: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), a);
    mesh.colored_vertex(rect.right_top(), b);
    mesh.colored_vertex(rect.right_bottom(), b);
    mesh.colored_vertex(rect.left_bottom(), a);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Paint an RGB histogram (counts per channel, 256 bins) as additive
/// translucent fills, so overlapping channels sum towards white.
/// `frozen` greys the plot out: it shows the last settled state.
pub fn histogram(
    ui: &mut Ui,
    h: &[[u32; 256]; 3],
    size: egui::Vec2,
    frozen: bool,
    clip_on: bool,
    values: Option<[String; 5]>,
) -> HistEvent {
    let mut ev = HistEvent::default();
    let id = ui.make_persistent_id("histogram");
    let live = values.is_some() && !frozen;
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if live {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter_at(rect);
    p.rect_filled(rect, theme::RADIUS as f32, theme::BG);
    // Clipping corners: shadows left, highlights right. They are buttons.
    let corners = [
        Rect::from_min_size(rect.left_top(), egui::vec2(16.0, 16.0)),
        Rect::from_min_size(
            rect.right_top() - egui::vec2(16.0, 0.0),
            egui::vec2(16.0, 16.0),
        ),
    ];
    let over_corner = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|q| corners.iter().any(|c| c.contains(q)));
    // The region under the pointer (or the one being dragged) gets the
    // Lightroom treatment: lit background, name and value, drag to edit.
    let region_at = |x: f32| {
        let t = ((x - rect.left()) / rect.width()).clamp(0.0, 0.9999);
        HistRegion::ALL[(t * 5.0) as usize]
    };
    let drag_id = id.with("region");
    let mut region = None;
    if live {
        if resp.drag_started()
            && let Some(q) = resp.interact_pointer_pos()
        {
            ui.data_mut(|d| d.insert_temp(drag_id, region_at(q.x)));
        }
        if resp.dragged() {
            region = ui.data(|d| d.get_temp::<HistRegion>(drag_id));
        } else if !over_corner {
            region = resp.hover_pos().map(|q| region_at(q.x));
        }
    }
    if let Some(r) = region {
        let w = rect.width() / 5.0;
        let band = Rect::from_min_size(
            rect.left_top() + egui::vec2(w * r as usize as f32, 0.0),
            egui::vec2(w, rect.height()),
        );
        p.rect_filled(band, 0.0, Color32::from_white_alpha(14));
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    let plot = rect.shrink2(egui::vec2(6.0, 6.0));
    let max = h
        .iter()
        .flat_map(|c| c[2..254].iter())
        .copied()
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    let cols = if frozen {
        [(95u8, 95u8, 95u8); 3]
    } else {
        [(235u8, 72u8, 72u8), (72, 200, 96), (80, 130, 255)]
    };
    for (c, &(r, g, b)) in cols.iter().enumerate() {
        let y = |v: u32| plot.bottom() - plot.height() * (v as f32 / max).sqrt().min(1.0);
        let x = |i: usize| plot.left() + plot.width() * i as f32 / 255.0;
        // Additive colour: alpha 0 in premultiplied space.
        let fill = Color32::from_rgba_premultiplied(
            (r as f32 * 0.38) as u8,
            (g as f32 * 0.38) as u8,
            (b as f32 * 0.38) as u8,
            0,
        );
        let mut mesh = egui::Mesh::default();
        for (i, &v) in h[c].iter().enumerate() {
            mesh.colored_vertex(egui::pos2(x(i), plot.bottom()), fill);
            mesh.colored_vertex(egui::pos2(x(i), y(v)), fill);
            if i > 0 {
                let k = (i * 2) as u32;
                mesh.add_triangle(k - 2, k - 1, k);
                mesh.add_triangle(k - 1, k, k + 1);
            }
        }
        p.add(egui::Shape::mesh(mesh));
        let pts: Vec<_> = h[c]
            .iter()
            .enumerate()
            .map(|(i, &v)| egui::pos2(x(i), y(v)))
            .collect();
        p.add(egui::Shape::line(
            pts,
            egui::Stroke::new(
                1.0,
                Color32::from_rgba_premultiplied(r / 2, g / 2, b / 2, 0),
            ),
        ));
    }
    // Clipping warnings: a corner triangle in the clipped channels' colour
    // when more than 0.1 % of the pixels sit at 0 or 255; an outline when
    // nothing clips. Click to show the clipping overlay (J).
    let total = h[0].iter().sum::<u32>().max(1) as f32;
    for (k, (end, left)) in [(0usize, true), (255, false)].into_iter().enumerate() {
        let mut col = [0u8; 3];
        for c in 0..3 {
            if h[c][end] as f32 / total > 0.001 {
                col[c] = 255;
            }
        }
        let clipped = col != [0; 3];
        let fill = if col == [255; 3] {
            Color32::WHITE
        } else {
            Color32::from_rgb(col[0].max(60), col[1].max(60), col[2].max(60))
        };
        let (x0, dx) = if left {
            (rect.left() + 3.0, 8.0)
        } else {
            (rect.right() - 3.0, -8.0)
        };
        let y0 = rect.top() + 3.0;
        let tri = vec![
            egui::pos2(x0, y0),
            egui::pos2(x0 + dx, y0),
            egui::pos2(x0, y0 + 8.0),
        ];
        let hot = ui
            .interact(corners[k], id.with(("clip", k)), Sense::click())
            .on_hover_text("Show clipping (J)")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hot.clicked() {
            ev.clip_toggle = true;
        }
        let ring = if clip_on {
            theme::ACCENT
        } else if hot.hovered() {
            theme::TEXT
        } else {
            theme::FAINT
        };
        p.add(egui::Shape::convex_polygon(
            tri,
            if clipped { fill } else { Color32::TRANSPARENT },
            egui::Stroke::new(if clip_on { 1.5 } else { 1.0 }, ring),
        ));
    }
    if let (Some(r), Some(values)) = (region, values.as_ref()) {
        let g = p.layout_no_wrap(
            format!("{}  {}", r.name(), values[r as usize]),
            theme::medium(11.0),
            theme::TEXT,
        );
        p.galley(
            egui::pos2(rect.left() + 8.0, rect.bottom() - g.size().y - 5.0),
            g,
            theme::TEXT,
        );
        if resp.dragged() {
            ev.drag = Some((r, resp.drag_delta().x));
        }
        if resp.double_clicked() {
            ev.reset = Some(r);
        }
    }
    ev.active = resp.dragged();
    ev
}

/// The five tonal regions of the histogram, as in Lightroom.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HistRegion {
    Blacks,
    Darks,
    Exposure,
    Lights,
    Whites,
}

impl HistRegion {
    pub const ALL: [HistRegion; 5] = [
        HistRegion::Blacks,
        HistRegion::Darks,
        HistRegion::Exposure,
        HistRegion::Lights,
        HistRegion::Whites,
    ];
    pub fn name(self) -> &'static str {
        match self {
            HistRegion::Blacks => "Blacks",
            HistRegion::Darks => "Shadows",
            HistRegion::Exposure => "Exposure",
            HistRegion::Lights => "Highlights",
            HistRegion::Whites => "Whites",
        }
    }
}

/// What the user did in the histogram this frame. Crate-private: the type
/// is never named outside the histogram, but [`histogram`] returns it to
/// callers elsewhere in the crate, so it cannot be fully private.
#[derive(Default)]
pub(crate) struct HistEvent {
    /// A clipping triangle was clicked.
    pub clip_toggle: bool,
    /// Horizontal drag (points) in a region.
    pub drag: Option<(HistRegion, f32)>,
    /// Double-click in a region.
    pub reset: Option<HistRegion>,
    /// A drag is in progress.
    pub active: bool,
}

/// Plot the three channel curves (x = negative input, y = positive output).
pub fn curves_plot(ui: &mut Ui, samples: &[[f32; 4]], size: egui::Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, theme::RADIUS as f32, theme::BG);
    for i in 1..4 {
        let t = i as f32 / 4.0;
        let s = egui::Stroke::new(1.0, theme::LINE);
        p.line_segment(
            [
                egui::pos2(rect.left() + rect.width() * t, rect.top()),
                egui::pos2(rect.left() + rect.width() * t, rect.bottom()),
            ],
            s,
        );
        p.line_segment(
            [
                egui::pos2(rect.left(), rect.top() + rect.height() * t),
                egui::pos2(rect.right(), rect.top() + rect.height() * t),
            ],
            s,
        );
    }
    let cols = [
        Color32::from_rgb(235, 88, 88),
        Color32::from_rgb(88, 205, 110),
        Color32::from_rgb(96, 145, 255),
    ];
    for c in 0..3 {
        let pts: Vec<egui::Pos2> = samples
            .iter()
            .map(|s| {
                egui::pos2(
                    rect.left() + s[0] * rect.width(),
                    rect.bottom() - s[c + 1] * rect.height(),
                )
            })
            .collect();
        p.add(egui::Shape::line(pts, egui::Stroke::new(1.5, cols[c])));
    }
}

/// Colours for the opposing-colour sliders (muted for the dark theme).
pub mod grad {
    use eframe::egui::Color32;
    const BLUE: Color32 = Color32::from_rgb(70, 112, 200);
    const YELLOW: Color32 = Color32::from_rgb(208, 184, 70);
    const GREEN: Color32 = Color32::from_rgb(72, 168, 88);
    const MAGENTA: Color32 = Color32::from_rgb(190, 78, 182);
    pub const TEMP: (Color32, Color32) = (BLUE, YELLOW);
    pub const TINT: (Color32, Color32) = (GREEN, MAGENTA);
    pub const RED_CYAN: (Color32, Color32) = (
        Color32::from_rgb(200, 76, 76),
        Color32::from_rgb(62, 180, 190),
    );
    pub const GREEN_MAGENTA: (Color32, Color32) = (GREEN, MAGENTA);
    pub const BLUE_YELLOW: (Color32, Color32) = (BLUE, YELLOW);
}
