use super::stroke::{Polyline, resample};
use super::*;

const W: usize = 400;
const H: usize = 300;

/// A gentle gradient with fine per-pixel grain.
fn scene() -> Vec<[f32; 3]> {
    (0..W * H)
        .map(|k| {
            let (x, y) = ((k % W) as f32, (k / W) as f32);
            let grain = 1.0 + 0.02 * ((x * 12.9898 + y * 78.233).sin() * 43758.547).fract();
            let v = (0.2 + 0.3 * x / W as f32) * grain;
            [v, v * 0.8, v * 0.6]
        })
        .collect()
}

fn dust(d: &mut [[f32; 3]], x: usize, y: usize, r: isize) {
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r * r {
                let k = (y as isize + dy) as usize * W + (x as isize + dx) as usize;
                d[k] = [0.9, 0.9, 0.9];
            }
        }
    }
}

fn spot(x: f32, y: f32, sx: f32, sy: f32, r: f32) -> HealSpot {
    HealSpot {
        at: [(x + 0.5) / W as f32, (y + 0.5) / H as f32],
        from: [(sx + 0.5) / W as f32, (sy + 0.5) / H as f32],
        radius: r / W as f32,
        ..Default::default()
    }
}

#[test]
fn a_speck_goes_and_the_rest_of_the_frame_stays() {
    let clean = scene();
    let mut dirty = clean.clone();
    dust(&mut dirty, 100, 100, 4);
    let healed = apply(&dirty, W, H, &[spot(100.0, 100.0, 160.0, 100.0, 10.0)]);
    for y in 0..H {
        for x in 0..W {
            let k = y * W + x;
            let dist = ((x as f32 - 100.0).powi(2) + (y as f32 - 100.0).powi(2)).sqrt();
            if dist >= 10.5 {
                assert_eq!(healed[k], dirty[k], "changed outside the spot at {x},{y}");
            } else {
                // The source is brighter (the gradient), which must not show.
                let ratio = healed[k][0] / clean[k][0];
                assert!((ratio - 1.0).abs() < 0.05, "at {x},{y}: {ratio}");
            }
        }
    }
}

#[test]
fn the_seam_follows_the_frame_when_the_source_differs() {
    let clean = scene();
    // Far to the right the source is much brighter than the frame around the spot.
    let healed = apply(&clean, W, H, &[spot(60.0, 150.0, 340.0, 150.0, 20.0)]);
    for x in 40..=80usize {
        let k = 150 * W + x;
        let ratio = healed[k][1] / clean[k][1];
        assert!((ratio - 1.0).abs() < 0.04, "at x {x}: {ratio}");
    }
}

#[test]
fn clone_copies_the_source_as_it_is_and_opacity_blends() {
    let clean = scene();
    let centre = 150 * W + 60;
    let source = 150 * W + 340;
    let mut s = spot(60.0, 150.0, 340.0, 150.0, 20.0);
    s.mode = HealMode::Clone;
    let cloned = apply(&clean, W, H, std::slice::from_ref(&s));
    assert!((cloned[centre][0] / clean[source][0] - 1.0).abs() < 1e-4);

    s.opacity = 50.0;
    let half = apply(&clean, W, H, std::slice::from_ref(&s));
    // Half way in density between the frame and the source.
    let expect = (clean[centre][0] * clean[source][0]).sqrt();
    assert!((half[centre][0] / expect - 1.0).abs() < 1e-3);

    s.opacity = 0.0;
    assert_eq!(apply(&clean, W, H, std::slice::from_ref(&s)), clean);
}

#[test]
fn the_spot_map_lights_up_a_speck() {
    let mut d = vec![[0.5f32; 3]; W * H];
    d[100 * W + 100] = [1.5; 3];
    let map = spot_map(&d, W, H);
    assert!(map[100 * W + 100] > 0.03);
    assert!(map[20 * W + 20] < 1e-5);
}

#[test]
fn the_grain_of_the_source_comes_through() {
    let clean = scene();
    let flat = vec![[0.3, 0.3, 0.3]; W * H];
    // Heal a featureless frame from a copy of it with grain painted in the source area.
    let mut frame = flat.clone();
    for y in 130..=170 {
        for x in 280..=320 {
            frame[y * W + x] = clean[y * W + x];
        }
    }
    let healed = apply(&frame, W, H, &[spot(100.0, 150.0, 300.0, 150.0, 15.0)]);
    let spread = |d: &[[f32; 3]]| {
        let row: Vec<f32> = (95..=105).map(|x| d[150 * W + x][0]).collect();
        row.iter().cloned().fold(f32::MIN, f32::max) - row.iter().cloned().fold(f32::MAX, f32::min)
    };
    assert_eq!(spread(&flat), 0.0);
    assert!(spread(&healed) > 0.002, "grain was smoothed away");
}

#[test]
fn spots_land_on_the_same_place_at_every_resolution() {
    // The same speck in the same normalised place, at half the size.
    let mut big = scene();
    dust(&mut big, 200, 150, 6);
    let s = spot(200.0, 150.0, 260.0, 150.0, 12.0);
    let (small, sw, sh) = crate::engine::decode::downscale(&big, W, H, W / 2);
    let healed = apply(&small, sw, sh, std::slice::from_ref(&s));
    let centre = healed[sh / 2 * sw + sw / 2];
    assert!(centre[0] < 0.6, "the speck is still there: {centre:?}");
}

#[test]
fn a_spot_at_the_frame_edge_is_safe() {
    let d = scene();
    for at in [(0.0, 0.0), (399.0, 299.0), (0.0, 299.0)] {
        let healed = apply(&d, W, H, &[spot(at.0, at.1, 200.0, 150.0, 30.0)]);
        assert!(healed.iter().flatten().all(|v| v.is_finite()));
    }
    let off = apply(&d, W, H, &[spot(-100.0, -100.0, 200.0, 150.0, 5.0)]);
    assert_eq!(off, d);
}

#[test]
fn exports_and_previews_get_the_spots_through_the_negative() {
    use crate::engine::pipeline::{prepare_negative, resolve_base};
    use crate::engine::settings::Settings;
    let src = crate::engine::testchart::negative(0.0).src;
    // Chroma noise reduction would spread the change by its radius.
    let mut s = Settings {
        chroma_denoise: 0.0,
        ..Default::default()
    };
    let base = resolve_base(&src, &s, None);
    let plain = prepare_negative(&src, &s, base);
    s.heal.push(HealSpot {
        at: [0.5, 0.5],
        from: [0.3, 0.3],
        radius: 0.02,
        ..Default::default()
    });
    // Geometry doesn't move the spot: the turned frame changes the same place.
    s.rotation = 1;
    let healed = prepare_negative(&src, &s, base);
    s.heal.clear();
    let turned = prepare_negative(&src, &s, base);
    let changed: Vec<usize> = (0..healed.data.len())
        .filter(|&k| healed.data[k] != turned.data[k])
        .collect();
    assert!(!changed.is_empty(), "the spot did nothing");
    let reach = 0.02 * src.width.max(src.height) as f32 + 2.0;
    let (mx, my) = (
        (healed.width as f32 - 1.0) / 2.0,
        (healed.height as f32 - 1.0) / 2.0,
    );
    for k in changed {
        let (x, y) = ((k % healed.width) as f32, (k / healed.width) as f32);
        assert!(
            (x - mx).hypot(y - my) <= reach,
            "changed far off at {x},{y}"
        );
    }
    assert_eq!(plain.width, healed.height);
}

#[test]
fn the_source_search_picks_matching_clean_ground() {
    // Bright on the left, dark on the right: a spot in the bright part stays there.
    let mut d: Vec<[f32; 3]> = (0..W * H)
        .map(|k| if k % W < 200 { [0.6; 3] } else { [0.05; 3] })
        .collect();
    let at = [150.5 / W as f32, 150.5 / H as f32];
    let r = 10.0 / W as f32;
    let all = |_: [f32; 2]| true;
    let from = find_source(&d, W, H, at, &[], r, &all);
    assert!(from[0] * (W as f32) < 190.0, "crossed the edge: {from:?}");

    // Dust where the search looks first is passed over.
    let first = [from[0] * W as f32 - 0.5, from[1] * H as f32 - 0.5];
    for dy in -4..=4isize {
        for dx in -4..=4isize {
            let k = (first[1] as isize + dy) as usize * W + (first[0] as isize + dx) as usize;
            d[k] = [0.01; 3];
        }
    }
    let next = find_source(&d, W, H, at, &[], r, &all);
    assert_ne!(next, from, "chose the dusty place");

    // Only inside what `allowed` lets through.
    let left = |p: [f32; 2]| p[0] < 0.2;
    let kept = find_source(&d, W, H, [0.1, 0.5], &[], r, &left);
    assert!(kept[0] + r <= 0.2, "left the allowed area: {kept:?}");
}

/// A stroke through pixel points.
fn stroke(pts: &[(f32, f32)], sx: f32, sy: f32, r: f32) -> HealSpot {
    let uv: Vec<[f32; 2]> = pts
        .iter()
        .map(|(x, y)| [(x + 0.5) / W as f32, (y + 0.5) / H as f32])
        .collect();
    let (at, path) = HealSpot::stroke(&uv);
    HealSpot {
        from: [at[0] + sx / W as f32, at[1] + sy / H as f32],
        at,
        path,
        radius: r / W as f32,
        ..Default::default()
    }
}

#[test]
fn a_painted_stroke_heals_a_scratch_and_nothing_else() {
    let clean = scene();
    let mut dirty = clean.clone();
    // A bent hair from (80, 60) to (240, 120).
    let pts: Vec<(f32, f32)> = (0..=16)
        .map(|k| {
            let t = k as f32 / 16.0;
            (80.0 + 160.0 * t, 60.0 + 60.0 * t * t)
        })
        .collect();
    for w in pts.windows(2) {
        for k in 0..=20 {
            let t = k as f32 / 20.0;
            let x = (w[0].0 + (w[1].0 - w[0].0) * t).round() as usize;
            let y = (w[0].1 + (w[1].1 - w[0].1) * t).round() as usize;
            dirty[y * W + x] = [0.9; 3];
        }
    }
    // Copied from below, where the gradient is the same, and from the right,
    // where it is brighter: the seam follows the frame either way.
    for (sx, sy) in [(0.0, 120.0), (60.0, 120.0)] {
        let s = stroke(&pts, sx, sy, 6.0);
        let healed = apply(&dirty, W, H, std::slice::from_ref(&s));
        let line = Polyline::new(pts.iter().map(|p| [p.0, p.1]).collect(), 8.0);
        for y in 0..H {
            for x in 0..W {
                let k = y * W + x;
                let d = line.dist([x as f32, y as f32]);
                if d >= 6.5 {
                    assert_eq!(healed[k], dirty[k], "changed outside the stroke at {x},{y}");
                } else if d < 4.0 {
                    let ratio = healed[k][0] / clean[k][0];
                    assert!((ratio - 1.0).abs() < 0.05, "at {x},{y} from {sx}: {ratio}");
                }
            }
        }
    }
}

#[test]
fn a_stroke_s_source_lies_clear_of_it() {
    let d = scene();
    let pts: Vec<[f32; 2]> = (0..=10)
        .map(|k| {
            let t = k as f32 / 10.0;
            [
                (100.0 + 200.0 * t + 0.5) / W as f32,
                (150.5 + 30.0 * t) / H as f32,
            ]
        })
        .collect();
    let (at, path) = HealSpot::stroke(&pts);
    let r = 8.0 / W as f32;
    let from = find_source(&d, W, H, at, &path, r, &|_| true);
    let (dx, dy) = ((from[0] - at[0]) * W as f32, (from[1] - at[1]) * H as f32);
    let px: Vec<[f32; 2]> = pts
        .iter()
        .map(|p| [p[0] * W as f32, p[1] * H as f32])
        .collect();
    let line = Polyline::new(px.clone(), 40.0);
    for p in resample(&px, 2.0) {
        assert!(
            line.dist([p[0] + dx, p[1] + dy]) >= 19.9,
            "the source overlaps the stroke"
        );
        let (x, y) = (p[0] + dx, p[1] + dy);
        assert!(x >= 8.0 && y >= 8.0 && x <= W as f32 - 9.0 && y <= H as f32 - 9.0);
    }
}

#[test]
fn old_sidecar_spots_load_as_round_spots() {
    let s: HealSpot =
        serde_json::from_str(r#"{"at":[0.1,0.2],"from":[0.3,0.2],"radius":0.01}"#).unwrap();
    assert!(s.path.is_empty());
    assert_eq!(s.points(), vec![[0.1, 0.2]]);
    assert!(!serde_json::to_string(&s).unwrap().contains("path"));
}
