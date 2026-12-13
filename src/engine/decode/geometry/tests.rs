use super::geometry;
use super::map::GeometryMap;
use super::orient::{source_index_map, turned_source};
use super::transform::straightened_size;

#[test]
fn the_geometry_map_finds_a_pixel_where_geometry_puts_it() {
    let (w, h) = (90usize, 60usize);
    for rotation in 0..4u8 {
        for flip in [false, true] {
            for angle in [0.0f32, 3.0, -7.5] {
                for insets in [[0.0; 4], [10.0, 5.0, 20.0, 15.0]] {
                    let (sx, sy) = (40usize, 30usize);
                    // A smooth blob, so its centre survives bilinear resampling.
                    let mut d = vec![[0.0f32; 3]; w * h];
                    for dy in -3..=3isize {
                        for dx in -3..=3isize {
                            let v = 1.0 - (dx * dx + dy * dy) as f32 / 20.0;
                            d[(sy as isize + dy) as usize * w + (sx as isize + dx) as usize] =
                                [v.max(0.0); 3];
                        }
                    }
                    let (out, ow, oh) = geometry(&d, w, h, rotation, flip, angle, insets);
                    let map = GeometryMap::new(w, h, rotation, flip, angle, insets);
                    assert_eq!(map.out, (ow, oh));
                    let (mut mx, mut my, mut m) = (0.0f32, 0.0f32, 0.0f32);
                    for (k, p) in out.iter().enumerate() {
                        mx += (k % ow) as f32 * p[0];
                        my += (k / ow) as f32 * p[0];
                        m += p[0];
                    }
                    let (vx, vy) = map.to_view(sx as f32, sy as f32);
                    let (dx, dy) = (mx / m - vx, my / m - vy);
                    assert!(
                        dx.abs() < 0.3 && dy.abs() < 0.3,
                        "rot {rotation} flip {flip} angle {angle}: off by {dx},{dy}"
                    );
                    let (bx, by) = map.to_source(vx, vy);
                    assert!((bx - sx as f32).abs() < 1e-3 && (by - sy as f32).abs() < 1e-3);
                }
            }
        }
    }
}

#[test]
fn the_source_index_map_matches_the_turn_flip_geometry() {
    let (w, h) = (7usize, 5usize);
    for rotation in 0..4u8 {
        for flip_h in [false, true] {
            let (tw, th) = if rotation % 2 == 1 { (h, w) } else { (w, h) };
            let (origin, step_x, step_y) = source_index_map(w, h, rotation, flip_h);
            for ty in 0..th {
                for tx in 0..tw {
                    let (fx, fy) = if flip_h { (tw - 1 - tx, ty) } else { (tx, ty) };
                    let (sx, sy) = turned_source(w, h, rotation, fx, fy);
                    let got = (origin + tx as isize * step_x + ty as isize * step_y) as usize;
                    assert_eq!(
                        got,
                        sy * w + sx,
                        "rot {rotation} flip {flip_h} at ({tx}, {ty})"
                    );
                }
            }
        }
    }
}

/// The pre-fusion formulation: per-pixel source coordinates and `get`.
fn geometry_reference(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    rotation: u8,
    flip_h: bool,
    straighten_deg: f32,
    insets: [f32; 4],
) -> (Vec<[f32; 3]>, usize, usize) {
    let rotation = rotation % 4;
    let (tw, th) = if rotation % 2 == 1 { (h, w) } else { (w, h) };
    let angle = (straighten_deg.abs() >= 0.01 && tw >= 2 && th >= 2).then(|| {
        let a = straighten_deg.to_radians();
        (a.cos(), a.sin())
    });
    let (sw, sh) = match angle {
        Some((c, s)) => straightened_size(tw as f32, th as f32, c, s),
        None => (tw, th),
    };
    let inset = |v: f32, size: usize| ((v.clamp(0.0, 45.0) / 100.0) * size as f32) as usize;
    let (l, t) = (inset(insets[0], sw), inset(insets[1], sh));
    let (r, b) = (inset(insets[2], sw), inset(insets[3], sh));
    let ow = sw.saturating_sub(l + r).max(1);
    let oh = sh.saturating_sub(t + b).max(1);
    let get = |tx: usize, ty: usize| -> [f32; 3] {
        let (fx, fy) = if flip_h { (tw - 1 - tx, ty) } else { (tx, ty) };
        let (sx, sy) = turned_source(w, h, rotation, fx, fy);
        data[sy * w + sx]
    };
    let mut out = vec![[0.0f32; 3]; ow * oh];
    for y in 0..oh {
        for x in 0..ow {
            let p = match angle {
                Some((c, s)) => {
                    let (wf, hf) = (tw as f32, th as f32);
                    let (cx, cy) = ((wf - 1.0) / 2.0, (hf - 1.0) / 2.0);
                    let (ox, oy) = ((sw as f32 - 1.0) / 2.0, (sh as f32 - 1.0) / 2.0);
                    let (dx, dy) = ((l + x) as f32 - ox, (t + y) as f32 - oy);
                    let sx = (cx + dx * c + dy * s).clamp(0.0, wf - 1.001);
                    let sy = (cy - dx * s + dy * c).clamp(0.0, hf - 1.001);
                    let (x0, y0) = (sx as usize, sy as usize);
                    let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
                    let (a, b, cc, d) = (
                        get(x0, y0),
                        get(x0 + 1, y0),
                        get(x0, y0 + 1),
                        get(x0 + 1, y0 + 1),
                    );
                    [0, 1, 2].map(|k| {
                        (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy)
                            + (cc[k] * (1.0 - fx) + d[k] * fx) * fy
                    })
                }
                None => get(l + x, t + y),
            };
            out[y * ow + x] = p;
        }
    }
    (out, ow, oh)
}

#[test]
fn the_fused_geometry_matches_the_separate_steps() {
    let (w, h) = (37usize, 23usize);
    // A linear ramp: bilinear sampling reproduces it exactly, so any real
    // difference can only come from a wrong index or weight.
    let data: Vec<[f32; 3]> = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            [
                x * 0.31 + y * 0.17,
                x * 0.11 - y * 0.29 + 5.0,
                (x + y) * 0.05,
            ]
        })
        .collect();
    for rotation in 0..4u8 {
        for flip_h in [false, true] {
            for angle in [0.0f32, 1.7, -7.5, 12.3] {
                for insets in [[0.0; 4], [5.0; 4], [10.0, 5.0, 20.0, 15.0]] {
                    let (got, gw, gh) = geometry(&data, w, h, rotation, flip_h, angle, insets);
                    let (want, ww, wh) =
                        geometry_reference(&data, w, h, rotation, flip_h, angle, insets);
                    assert_eq!(
                        (gw, gh),
                        (ww, wh),
                        "size rot {rotation} flip {flip_h} angle {angle} insets {insets:?}"
                    );
                    for (i, (a, b)) in got.iter().zip(&want).enumerate() {
                        for k in 0..3 {
                            assert!(
                                (a[k] - b[k]).abs() <= 1e-5,
                                "rot {rotation} flip {flip_h} angle {angle} insets {insets:?} \
                                 at {i} channel {k}: {} vs {}",
                                a[k],
                                b[k]
                            );
                        }
                    }
                }
            }
        }
    }
}
