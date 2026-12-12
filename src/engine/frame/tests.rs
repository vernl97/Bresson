use super::roll::{ROLL_DEVIATION, roll_geometry};
use super::*;
use crate::engine::settings::CropAspect;

const BASE: [f32; 3] = [0.6, 0.35, 0.2];

/// A camera scan of one frame: black holder, `rebate` px of film base,
/// then a textured image, rotated by `deg` (clockwise) about the centre.
fn scan(w: usize, h: usize, holder: usize, rebate: usize, deg: f32) -> SourceImage {
    let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let data = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32 - cx, (i / w) as f32 - cy);
            // Undo the rotation to find the film coordinate.
            let (fx, fy) = (x * c + y * s + cx, -x * s + y * c + cy);
            let (hx, hy) = (holder as f32, holder as f32);
            let inside = |m: f32| fx >= m && fy >= m && fx < w as f32 - m && fy < h as f32 - m;
            if !inside(hx.min(hy)) {
                [0.004; 3]
            } else if !inside((holder + rebate) as f32) {
                BASE
            } else {
                let t = 0.08 + 0.4 * (((fx / 37.0).sin() * (fy / 23.0).cos()) * 0.5 + 0.5);
                BASE.map(|b| b * t)
            }
        })
        .collect();
    SourceImage {
        width: w,
        height: h,
        data,
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: Default::default(),
    }
}

/// Share of border pixels left after applying `d`, and the share of the
/// frame kept.
fn leftover(src: &SourceImage, d: Detected) -> (f32, f32) {
    let (px, w, h) = decode::geometry(
        &src.data,
        src.width,
        src.height,
        0,
        false,
        d.straighten,
        d.crop,
    );
    let b = px.iter().filter(|p| is_border(**p, BASE)).count();
    (
        b as f32 / px.len() as f32,
        (w * h) as f32 / (src.width * src.height) as f32,
    )
}

fn free() -> Settings {
    Settings {
        crop_aspect: CropAspect::Free,
        ..Settings::default()
    }
}

#[test]
fn auto_crop_keeps_the_original_aspect() {
    let src = scan(300, 200, 12, 10, 0.0);
    let s = Settings::default();
    let d = detect(&src, &s, BASE).expect("frame");
    let (w, h) = (100.0 - d.crop[0] - d.crop[2], 100.0 - d.crop[1] - d.crop[3]);
    let frame = src.width as f32 / src.height as f32;
    assert!((w / h * frame - frame).abs() < 0.01, "{d:?}");
}

#[test]
fn finds_frame_inside_holder_and_rebate() {
    let src = scan(1200, 800, 60, 40, 0.0);
    let d = detect(&src, &free(), BASE).expect("frame");
    // Border is 100 px: 8.33 % of the width, 12.5 % of the height.
    let want = [8.33 + SAFETY, 12.5 + SAFETY, 8.33 + SAFETY, 12.5 + SAFETY];
    for k in 0..4 {
        assert!((d.crop[k] - want[k]).abs() < 1.0, "{:?}", d.crop);
    }
    assert_eq!(d.straighten, 0.0);
    assert!(leftover(&src, d).0 < 0.002);
}

#[test]
fn straightens_a_tilted_frame() {
    for deg in [2.0f32, -1.5] {
        let src = scan(1200, 800, 90, 40, deg);
        let d = detect(&src, &free(), BASE).expect("frame");
        assert!(
            (d.straighten + deg).abs() < 0.3,
            "tilt {deg}: straighten {}",
            d.straighten
        );
        let (left, kept) = leftover(&src, d);
        assert!(left < 0.002, "tilt {deg}: {left} border left, {d:?}");
        assert!(kept > 0.5, "tilt {deg}: kept {kept}, {d:?}");
    }
}

#[test]
fn borderless_scan_is_left_alone() {
    let src = scan(1200, 800, 0, 0, 0.0);
    let d = detect(&src, &free(), BASE).expect("frame");
    assert_eq!(d.crop, [0.0; 4]);
    assert_eq!(d.straighten, 0.0);
}

#[test]
fn thin_shadows_at_the_edge_are_kept() {
    // A dark (on the print) scene area running off the right edge: on
    // the negative it is nearly as clear as the base, but textured
    // (like raw0074: mean 0.83–0.98 of the base, sd 0.05–0.08).
    let mut src = scan(1200, 800, 0, 0, 0.0);
    for (i, p) in src.data.iter_mut().enumerate() {
        let (x, y) = (i % 1200, i / 1200);
        if x > 900 {
            let (xf, yf) = (x as f32, y as f32);
            let t = 0.91 + 0.14 * ((xf / 7.0 + yf / 5.0).sin() * (yf / 11.0 - xf / 13.0).cos());
            *p = BASE.map(|b| b * t);
        }
    }
    let d = detect(&src, &free(), BASE).expect("frame");
    assert!(d.crop[2] < 2.0, "{d:?}");
}

/// A night scene is mostly as clear as the base, so the rebate's edge
/// disappears into it (Budapest-p): it takes the geometry the roll's
/// other frames share, as does a detection far from theirs.
#[test]
fn night_frame_takes_the_roll_crop() {
    let normal = detect(&scan(1200, 800, 60, 40, 0.0), &free(), BASE).expect("frame");
    let mut night = scan(1200, 800, 60, 40, 0.0);
    for p in night.data.iter_mut() {
        if p[0] < BASE[0] && p[0] > 0.01 {
            // Image: 0.96–1.0 of the base, barely textured.
            let t = (p[0] / BASE[0] - 0.08) / 0.4;
            *p = BASE.map(|b| b * (0.96 + 0.04 * t));
        }
    }
    let found = detect(&night, &free(), BASE);
    assert_ne!(found.map(|d| d.crop), Some(normal.crop), "{found:?}");
    let roll = roll_geometry(&[normal; 3]);
    let settled = settle(found, roll).expect("roll crop");
    for k in 0..4 {
        assert!(
            (settled.crop[k] - normal.crop[k]).abs() <= ROLL_DEVIATION,
            "{settled:?}"
        );
    }
    assert_eq!(settle(None, roll), Some(normal));
    // Sides far from the roll's are replaced, near ones kept.
    let stray = Detected {
        crop: [38.0, 30.0, normal.crop[2] - 2.0, normal.crop[3] + 2.0],
        straighten: 3.0,
    };
    assert_eq!(
        settle(Some(stray), roll),
        Some(Detected {
            crop: [normal.crop[0], normal.crop[1], stray.crop[2], stray.crop[3]],
            straighten: normal.straighten,
        })
    );
    let near = Detected {
        crop: normal.crop.map(|v| v + 2.0),
        straighten: 0.5,
    };
    assert_eq!(settle(Some(near), roll), Some(near));
    // Too few frames make no roll crop.
    assert_eq!(roll_geometry(&[normal; 2]), None);
    assert_eq!(settle(None, None), None);
}

/// A lost side clears the rebate wherever the film put it: the roll's
/// widest inset, with strays left out, from frames of the same shape.
#[test]
fn lost_side_takes_the_widest_of_its_shape() {
    let d = |crop| Detected {
        crop,
        straighten: 0.0,
    };
    let wide = [
        d([2.0, 5.6, 2.0, 1.5]),
        d([2.0, 2.0, 2.0, 5.5]),
        d([2.0, 1.2, 2.0, 5.3]),
        d([2.0, 30.0, 2.0, 1.0]),
    ];
    let tall = [d([5.6, 2.0, 1.5, 2.0]); 3];
    let shapes = roll_shapes(
        wide.iter()
            .map(|d| (true, *d))
            .chain(tall.iter().map(|d| (false, *d))),
    );
    let night = d([2.5, 36.0, 1.0, 0.0]);
    let got = settle(Some(night), shapes.of(true)).unwrap().crop;
    assert_eq!(got, [2.5, 5.6, 1.0, 0.0]);
    // Portrait frames don't touch it, and it doesn't touch them.
    assert_eq!(shapes.of(false).unwrap().median.crop, tall[0].crop);
    // Too few frames of a shape: the whole roll's.
    let few = roll_shapes(tall.iter().map(|d| (false, *d)));
    assert_eq!(few.of(true), few.of(false));
}

#[test]
fn blank_frame_is_rejected() {
    let mut src = scan(600, 400, 0, 0, 0.0);
    src.data.fill(BASE);
    assert_eq!(detect(&src, &free(), BASE), None);
}
