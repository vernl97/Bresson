//! Vector icons and icon buttons.

use eframe::egui::{self, Color32, Rect, Response, Sense, Ui, Vec2};

use super::theme;

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    /// Four squares: the roll's grid view.
    Grid,
    RotateLeft,
    RotateRight,
    Eyedropper,
    Folder,
    Warn,
    More,
    Close,
    /// A rejected frame: a struck circle, so it doesn't read as "close".
    Reject,
    /// View toggles of the editor's bottom bar.
    Before,
    Split,
    Flag,
    /// Back to the default value: an arrow turning anticlockwise.
    Reset,
    /// Undo and redo: the reset arrow, pointing back and forth.
    /// Crop bar: portrait / landscape swap, mirror, and the level line.
    Flip,
    Level,
    /// The crop tool: two overlapping corner brackets.
    Crop,
    /// Spot healing: a sticking plaster.
    Heal,
    /// Dodge & burn: a darkroom dodging wand, its disc half dark.
    Burn,
    /// The crop's aspect lock, closed and open.
    Lock,
    Unlock,
}

fn arc(c: egui::Pos2, r: f32, a0: f32, a1: f32, n: usize) -> Vec<egui::Pos2> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            egui::pos2(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect()
}

pub fn paint_icon(p: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    use egui::{Shape, Stroke, pos2, vec2};
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 20.0; // unit
    let st = Stroke::new((1.6 * s * 1.25).clamp(1.2, 1.6), color);
    let q = |x: f32, y: f32| pos2(c.x + x * s, c.y + y * s);
    let line = |pts: Vec<egui::Pos2>| Shape::line(pts, st);
    match icon {
        Icon::Grid => {
            for (x, y) in [(-3.4, -3.4), (3.4, -3.4), (-3.4, 3.4), (3.4, 3.4)] {
                let r = Rect::from_min_max(q(x - 2.4, y - 2.4), q(x + 2.4, y + 2.4));
                p.rect_stroke(r, 1.0, st, egui::StrokeKind::Middle);
            }
        }
        Icon::RotateLeft | Icon::RotateRight => {
            let flip = if icon == Icon::RotateLeft { -1.0 } else { 1.0 };
            // A frame with an arrow turning over it, so it can't read as undo:
            // clockwise on screen, ending in a head at the right.
            let r = 7.0 * s;
            let (a0, a1) = (-2.9_f32, -0.1_f32);
            let mx = |pt: egui::Pos2| pos2(c.x + (pt.x - c.x) * flip, pt.y);
            let frame = Rect::from_two_pos(mx(q(-7.5, 0.5)), mx(q(2.0, 8.5)));
            p.rect_stroke(frame, 1.0, st, egui::StrokeKind::Middle);
            let o = q(-1.0, 0.0);
            let pts: Vec<_> = arc(o, r, a0, a1, 20).into_iter().map(mx).collect();
            p.add(line(pts));
            let end = mx(pos2(o.x + r * a1.cos(), o.y + r * a1.sin()));
            let tangent = mx(pos2(c.x - a1.sin(), c.y + a1.cos())) - mx(c);
            let t = tangent.normalized();
            let n = vec2(-t.y, t.x);
            let tip = end + t * 3.2 * s;
            let base = end - t * 1.2 * s;
            p.add(Shape::convex_polygon(
                vec![tip, base + n * 3.4 * s, base - n * 3.4 * s],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Before => {
            // A picture with an arrow pointing back: the earlier state.
            let r = Rect::from_center_size(c, vec2(16.0 * s, 13.0 * s));
            p.rect_stroke(r, 2.0, st, egui::StrokeKind::Middle);
            let (tip, end) = (c - vec2(4.0 * s, 0.0), c + vec2(4.5 * s, 0.0));
            p.line_segment([tip, end], st);
            let h = 3.0 * s;
            p.add(Shape::line(
                vec![tip + vec2(h, -h), tip, tip + vec2(h, h)],
                st,
            ));
        }
        Icon::Split => {
            let r = Rect::from_center_size(c, vec2(16.0 * s, 13.0 * s));
            p.rect_stroke(r, 2.0, st, egui::StrokeKind::Middle);
            p.add(Shape::convex_polygon(
                vec![
                    r.left_top(),
                    pos2(r.center().x, r.top()),
                    pos2(r.center().x, r.bottom()),
                    r.left_bottom(),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Reset => {
            // Undo mirrors the reset arrow to point left; redo keeps it pointing right.
            let flip = 1.0;
            let at = |x: egui::Pos2| pos2(c.x + flip * (x.x - c.x), x.y);
            // A clockwise arc with an open top, ending in an arrowhead along its tangent.
            let r = 5.5 * s;
            let (a0, a1) = (-0.5f32, 4.0f32);
            p.add(Shape::line(
                arc(c, r, a0, a1, 24).into_iter().map(at).collect(),
                st,
            ));
            let end = c + r * vec2(a1.cos(), a1.sin());
            let t = vec2(-a1.sin(), a1.cos());
            let h = 3.6 * s;
            let rot = |v: egui::Vec2, a: f32| {
                vec2(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos())
            };
            p.add(Shape::line(
                vec![
                    at(end - rot(t, 0.7) * h),
                    at(end),
                    at(end - rot(t, -0.7) * h),
                ],
                st,
            ));
        }
        Icon::Flag => {
            p.add(line(vec![q(-5.0, -8.0), q(-5.0, 8.0)]));
            p.add(Shape::closed_line(
                vec![q(-5.0, -8.0), q(7.0, -4.0), q(-5.0, 0.0)],
                st,
            ));
        }
        Icon::Folder => {
            p.add(Shape::closed_line(
                vec![
                    q(-8.0, 6.5),
                    q(-8.0, -6.0),
                    q(-3.0, -6.0),
                    q(-1.5, -4.0),
                    q(8.0, -4.0),
                    q(8.0, 6.5),
                ],
                st,
            ));
            p.add(line(vec![q(-8.0, -1.0), q(8.0, -1.0)]));
        }
        Icon::Eyedropper => {
            p.add(line(vec![q(-7.0, 7.0), q(3.0, -3.0)]));
            p.add(Shape::line(
                vec![q(1.0, -5.0), q(5.0, -1.0)],
                Stroke::new(3.0 * s.max(0.6), color),
            ));
            p.circle_filled(q(5.0, -5.0), 2.5 * s, color);
        }
        Icon::Warn => {
            p.add(Shape::closed_line(
                vec![q(0.0, -8.0), q(8.5, 7.0), q(-8.5, 7.0)],
                st,
            ));
            p.add(line(vec![q(0.0, -2.5), q(0.0, 2.0)]));
            p.circle_filled(q(0.0, 4.6), 1.0 * s.max(0.8), color);
        }
        Icon::More => {
            for x in [-6.0, 0.0, 6.0] {
                p.circle_filled(q(x, 0.0), 1.6 * s.max(0.8), color);
            }
        }
        Icon::Close => {
            p.line_segment([q(-5.0, -5.0), q(5.0, 5.0)], st);
            p.line_segment([q(-5.0, 5.0), q(5.0, -5.0)], st);
        }
        Icon::Flip => {
            // Two halves of a frame about a dashed mirror line.
            for k in 0..4 {
                let y = -7.0 + 4.0 * k as f32;
                p.line_segment([q(0.0, y), q(0.0, y + 2.4)], st);
            }
            p.add(Shape::closed_line(
                vec![q(-2.0, -5.0), q(-8.0, 6.0), q(-2.0, 6.0)],
                st,
            ));
            p.add(Shape::closed_line(
                vec![q(2.0, -5.0), q(8.0, 6.0), q(2.0, 6.0)],
                st,
            ));
        }
        Icon::Level => {
            // A baseline and a tilted line from its end, with the angle between.
            p.line_segment([q(-8.0, 5.0), q(8.0, 5.0)], st);
            p.line_segment([q(-8.0, 5.0), q(7.0, -4.0)], st);
            p.add(line(arc(q(-8.0, 5.0), 8.0 * s, -0.55, 0.0, 8)));
        }
        Icon::Crop => {
            p.add(line(vec![q(-4.0, -9.0), q(-4.0, 4.0), q(9.0, 4.0)]));
            p.add(line(vec![q(-9.0, -4.0), q(4.0, -4.0), q(4.0, 9.0)]));
        }
        Icon::Heal => {
            // A capsule lying at 45°, with its pad across the middle.
            const R: f32 = 3.9;
            let k = std::f32::consts::FRAC_1_SQRT_2;
            let along = |t: f32, n: f32| q((t + n) * k, (n - t) * k);
            let (a, b) = (along(5.4, 0.0), along(-5.4, 0.0));
            let quarter = std::f32::consts::FRAC_PI_4;
            let half = std::f32::consts::PI;
            let mut outline = arc(a, R * s, -quarter - half / 2.0, -quarter + half / 2.0, 8);
            outline.extend(arc(
                b,
                R * s,
                -quarter + half / 2.0,
                -quarter + half * 1.5,
                8,
            ));
            p.add(Shape::closed_line(outline, st));
            p.line_segment([along(2.6, -R), along(2.6, R)], st);
            p.line_segment([along(-2.6, -R), along(-2.6, R)], st);
            p.circle_filled(along(0.0, -1.1), 0.75 * s, color);
            p.circle_filled(along(0.0, 1.1), 0.75 * s, color);
        }
        Icon::Burn => {
            let (centre, r) = (q(2.5, -2.5), 5.5 * s);
            p.circle_stroke(centre, r, st);
            // The disc's lower half filled: printed darker.
            let half = std::f32::consts::PI;
            let mut fill = arc(centre, r, -half / 4.0, half * 3.0 / 4.0, 12);
            fill.push(centre);
            p.add(Shape::convex_polygon(fill, color, egui::Stroke::NONE));
            p.line_segment([q(-1.4, 1.4), q(-8.0, 8.0)], st);
        }
        Icon::Lock | Icon::Unlock => {
            p.rect_stroke(
                Rect::from_min_max(q(-5.5, -1.0), q(5.5, 7.5)),
                1.5,
                st,
                egui::StrokeKind::Middle,
            );
            // An open shackle swings up and off its right-hand post.
            let lift = if icon == Icon::Lock { 0.0 } else { 2.5 };
            let mut shackle = vec![q(-3.5, -1.0 - lift)];
            shackle.extend(arc(
                q(0.0, -4.5 - lift),
                3.5 * s,
                std::f32::consts::PI,
                std::f32::consts::TAU,
                10,
            ));
            shackle.push(q(
                3.5,
                if icon == Icon::Lock {
                    -1.0
                } else {
                    -4.5 - lift
                },
            ));
            p.add(line(shackle));
        }
        Icon::Reject => {
            p.circle_stroke(c, 7.0 * s, st);
            p.line_segment([q(-4.9, -4.9), q(4.9, 4.9)], st);
        }
    }
}

/// Toolbar icon button: muted glyph that brightens on hover; `selected`
/// shows a soft surface behind it.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    tip: &str,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    icon_button_tinted(ui, icon, tip, selected, enabled, None)
}

/// [`icon_button`] with a fixed glyph colour (e.g. the accent export icon).
pub fn icon_button_tinted(
    ui: &mut Ui,
    icon: Icon,
    tip: &str,
    selected: bool,
    enabled: bool,
    tint: Option<Color32>,
) -> egui::Response {
    sized_icon_button(
        ui,
        IconButtonSpec {
            icon,
            tip,
            selected,
            enabled,
            tint,
            size: egui::vec2(32.0, 28.0),
            pad: 8.0,
        },
    )
}

/// Larger [`icon_button_tinted`] for the editor's top bar.
pub fn bar_button(
    ui: &mut Ui,
    icon: Icon,
    tip: &str,
    selected: bool,
    enabled: bool,
    tint: Option<Color32>,
) -> egui::Response {
    sized_icon_button(
        ui,
        IconButtonSpec {
            icon,
            tip,
            selected,
            enabled,
            tint,
            size: egui::vec2(40.0, 34.0),
            pad: 7.0,
        },
    )
}

/// Editor tool-strip button: enabled and untinted, with the tool strip's
/// tight 3-point padding.
pub fn tool_button(ui: &mut Ui, icon: Icon, tip: &str, selected: bool, size: Vec2) -> Response {
    sized_icon_button(
        ui,
        IconButtonSpec {
            icon,
            tip,
            selected,
            enabled: true,
            tint: None,
            size,
            pad: 3.0,
        },
    )
}

/// Parameters for [`sized_icon_button`], grouped so call sites stay readable
/// and adding a parameter does not widen a long argument list.
struct IconButtonSpec<'a> {
    icon: Icon,
    tip: &'a str,
    selected: bool,
    enabled: bool,
    tint: Option<Color32>,
    size: egui::Vec2,
    pad: f32,
}

fn sized_icon_button(ui: &mut Ui, spec: IconButtonSpec<'_>) -> egui::Response {
    let IconButtonSpec {
        icon,
        tip,
        selected,
        enabled,
        tint,
        size,
        pad,
    } = spec;
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    let hot = resp.hovered() && enabled;
    // Hover fades in over 100 ms rather than snapping.
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("hot"), hot, 0.1);
    if selected {
        p.rect_filled(rect, theme::RADIUS as f32, theme::HOVER);
    } else if t > 0.0 {
        p.rect_filled(rect, theme::RADIUS as f32, theme::SURFACE.gamma_multiply(t));
    }
    let col = match (enabled, tint) {
        (false, _) => theme::FAINT,
        (true, Some(t)) => t,
        (true, None) if hot || selected => theme::TEXT,
        (true, None) => theme::MUTED,
    };
    paint_icon(p, rect.shrink2(egui::vec2(pad, pad - 2.0)), icon, col);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tip));
    resp.on_hover_text(tip)
}
