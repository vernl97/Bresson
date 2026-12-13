//! Test-only scene generators: alternative films, dominated fields,
//! portraits, holders, lights and uneven illumination.

use super::color::{self, D50, PROPHOTO};
use super::{
    C41, CAMERA_MIX, COLORCHECKER, Chart, Film, HEIGHT, LIGHT, Patch, REBATE, WIDTH, reflectance,
    scan_on,
};
use crate::engine::decode::SourceImage;

/// A film whose layers cross over: the blue layer has a long soft toe and
/// the red layer shoulders early, so a grey drifts blue-yellow from
/// shadows to highlights and red-cyan in the highlights.
#[cfg(test)]
pub const CROSSOVER: Film = Film {
    toe: [0.2, 0.25, 0.45],
    shoulder: [1.0, f64::INFINITY, f64::INFINITY],
};

/// Camera RGB of the film where the scene had `refl`, exposed `ev` stops
/// over normal (mid grey at log exposure 0). `None` is unexposed rebate.
#[cfg(test)]
pub fn scan(refl: Option<[f64; 3]>, ev: f64) -> [f64; 3] {
    scan_on(&C41, refl, ev)
}

/// The chart shot on `film`.
#[cfg(test)]
pub fn negative_on(film: &Film, ev: f64) -> Chart {
    super::chart_on(film, ev)
}

/// A scene dominated by one colour: the grey ramp along the top, the six
/// neutral ColorChecker patches along the bottom, and `field` (CIELAB D50)
/// filling the rest (about 60 % of the frame). Auto colour balance must keep
/// the greys neutral without being pulled towards the field.
#[cfg(test)]
pub fn dominated(ev: f64, field: [f64; 3]) -> Chart {
    dominated_shaded(ev, field, 0.0)
}

/// [`dominated`] with the field shaded from `spread` L* darker on the left
/// to `spread` lighter on the right, like a lit surface (skin, sand, wood)
/// that spans many tones and so reaches every tonal step of the analysis.
#[cfg(test)]
pub fn dominated_shaded(ev: f64, field: [f64; 3], spread: f64) -> Chart {
    let ramp: Vec<f64> = (0..12)
        .map(|i| 0.02 * (0.9f64 / 0.02).powf(i as f64 / 11.0))
        .collect();
    let neutral_lab =
        |y: f64| color::xyz_to_lab(color::mat_vec(&color::rgb_to_xyz(&PROPHOTO), [y; 3]), D50);
    let mut patches: Vec<Patch> = ramp
        .iter()
        .map(|&y| neutral_lab(y))
        .chain(COLORCHECKER[18..].iter().copied())
        .map(|lab| Patch {
            lab,
            neutral: true,
            pixels: Vec::new(),
        })
        .collect();
    let refl: Vec<[f64; 3]> = ramp
        .iter()
        .map(|&y| [y; 3])
        .chain(COLORCHECKER[18..].iter().map(|l| reflectance(*l)))
        .collect();
    let (x0, x1) = (REBATE, WIDTH - REBATE);
    let shades: Vec<[f64; 3]> = (x0..x1)
        .map(|x| {
            let t = (x - x0) as f64 / (x1 - x0 - 1) as f64 * 2.0 - 1.0;
            reflectance([field[0] + spread * t, field[1], field[2]])
        })
        .collect();
    let (y0, y1) = (REBATE, HEIGHT - REBATE);
    let ramp_bottom = y0 + 56;
    let row_top = y1 - 56;
    let mut data = vec![[0.0f32; 3]; WIDTH * HEIGHT];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let i = y * WIDTH + x;
            let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
            let strip = |n: usize, top: usize, bottom: usize| {
                let w = (x1 - x0) as f64 / n as f64;
                let k = ((x - x0) as f64 / w) as usize;
                let fx = (x - x0) as f64 / w - k as f64;
                let fy = (y - top) as f64 / (bottom - top) as f64;
                (
                    k.min(n - 1),
                    (0.2..0.8).contains(&fx) && (0.2..0.8).contains(&fy),
                )
            };
            let r = if !inside {
                None
            } else if y < ramp_bottom || y >= row_top {
                let (p, centre) = if y < ramp_bottom {
                    strip(12, y0, ramp_bottom)
                } else {
                    let (k, c) = strip(6, row_top, y1);
                    (12 + k, c)
                };
                if centre {
                    patches[p].pixels.push(i);
                }
                Some(refl[p])
            } else {
                Some(shades[x - x0])
            };
            data[i] = scan(r, ev).map(|v| v as f32);
        }
    }
    let src = SourceImage {
        width: WIDTH,
        height: HEIGHT,
        data,
        to_melissa: color::to_f32(&color::mat_inv(&CAMERA_MIX)),
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: super::super::decode::SourceInfo {
            full_width: WIDTH,
            full_height: HEIGHT,
            ..Default::default()
        },
    };
    Chart { src, patches }
}

/// A portrait: a face (an ellipse of `face`, CIELAB D50, shaded 6 L*
/// across) in front of a `background` filling the frame, with the grey
/// ramp along the top. Patch 0 is the centre of the face, then the ramp.
#[cfg(test)]
pub fn portrait(ev: f64, background: [f64; 3], face: [f64; 3]) -> Chart {
    let ramp: Vec<f64> = (0..12)
        .map(|i| 0.02 * (0.9f64 / 0.02).powf(i as f64 / 11.0))
        .collect();
    let mut patches: Vec<Patch> = std::iter::once(Patch {
        lab: face,
        neutral: false,
        pixels: Vec::new(),
    })
    .chain(ramp.iter().map(|&y| Patch {
        lab: color::xyz_to_lab(color::mat_vec(&color::rgb_to_xyz(&PROPHOTO), [y; 3]), D50),
        neutral: true,
        pixels: Vec::new(),
    }))
    .collect();
    let (x0, x1) = (REBATE, WIDTH - REBATE);
    let (y0, y1) = (REBATE, HEIGHT - REBATE);
    let ramp_bottom = y0 + 56;
    let back = reflectance(background);
    let (cx, cy) = ((x0 + x1) as f64 / 2.0, (ramp_bottom + y1) as f64 / 2.0);
    let (rx, ry) = (0.11 * WIDTH as f64, 0.17 * HEIGHT as f64);
    let mut data = vec![[0.0f32; 3]; WIDTH * HEIGHT];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let i = y * WIDTH + x;
            let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
            let (u, v) = ((x as f64 - cx) / rx, (y as f64 - cy) / ry);
            let r = if !inside {
                None
            } else if y < ramp_bottom {
                let w = (x1 - x0) as f64 / 12.0;
                let k = (((x - x0) as f64 / w) as usize).min(11);
                let fx = (x - x0) as f64 / w - k as f64;
                let fy = (y - y0) as f64 / (ramp_bottom - y0) as f64;
                if (0.2..0.8).contains(&fx) && (0.2..0.8).contains(&fy) {
                    patches[1 + k].pixels.push(i);
                }
                Some([ramp[k]; 3])
            } else if u * u + v * v <= 1.0 {
                if u * u + v * v <= 0.25 {
                    patches[0].pixels.push(i);
                }
                Some(reflectance([face[0] + 3.0 * u, face[1], face[2]]))
            } else {
                Some(back)
            };
            data[i] = scan(r, ev).map(|v| v as f32);
        }
    }
    let src = SourceImage {
        width: WIDTH,
        height: HEIGHT,
        data,
        to_melissa: color::to_f32(&color::mat_inv(&CAMERA_MIX)),
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: super::super::decode::SourceInfo {
            full_width: WIDTH,
            full_height: HEIGHT,
            ..Default::default()
        },
    };
    Chart { src, patches }
}

/// Replace the rebate with a scanner holder or mask that reads `density`
/// above the base (many scans can't measure much more than 2–2.5 D).
#[cfg(test)]
pub fn with_holder(chart: &mut Chart, density: f64) {
    let holder = scan(None, 0.0).map(|v| (v * 10f64.powf(-density)) as f32);
    let (w, h) = (chart.src.width, chart.src.height);
    for (i, p) in chart.src.data.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        if x < REBATE || x >= w - REBATE || y < REBATE || y >= h - REBATE {
            *p = holder;
        }
    }
}

/// Put a light source (a lamp, 20× brighter than white) in a strip down
/// the left tenth of the frame. Returns the patches it doesn't cover.
#[cfg(test)]
pub fn with_light(chart: &mut Chart, ev: f64) -> Vec<usize> {
    let lamp = scan(Some([0.9 * 20.0; 3]), ev).map(|v| v as f32);
    let (w, h) = (chart.src.width, chart.src.height);
    let x1 = REBATE + (w - 2 * REBATE) / 10;
    let inside = |i: usize| {
        let (x, y) = (i % w, i / w);
        (REBATE..x1).contains(&x) && (REBATE..h - REBATE).contains(&y)
    };
    for (i, p) in chart.src.data.iter_mut().enumerate() {
        if inside(i) {
            *p = lamp;
        }
    }
    (0..chart.patches.len())
        .filter(|&k| !chart.patches[k].pixels.iter().any(|&i| inside(i)))
        .collect()
}

/// Uneven illumination (lens falloff plus a light source that is warmer at
/// the edges): camera RGB gain at normalised position `(u, v)`.
#[cfg(test)]
pub fn falloff(u: f64, v: f64, strength: f64) -> [f64; 3] {
    let r2 = ((u - 0.5).powi(2) + (v - 0.5).powi(2)) * 2.0;
    [0.80, 0.90, 1.0].map(|k| 1.0 - strength * k * r2)
}

/// Scan the chart through uneven illumination.
#[cfg(test)]
pub fn vignette(chart: &mut Chart, strength: f64) {
    let (w, h) = (chart.src.width, chart.src.height);
    for (i, p) in chart.src.data.iter_mut().enumerate() {
        let g = falloff(
            (i % w) as f64 / w as f64,
            (i / w) as f64 / h as f64,
            strength,
        );
        *p = std::array::from_fn(|c| p[c] * g[c] as f32);
    }
}

/// A flat-field frame: the bare light source shot through the same uneven
/// illumination, linear camera RGB.
#[cfg(test)]
pub fn flat_frame(strength: f64) -> SourceImage {
    let light = color::mat_vec(&CAMERA_MIX, [LIGHT * 0.7; 3]);
    let data = (0..WIDTH * HEIGHT)
        .map(|i| {
            let g = falloff(
                (i % WIDTH) as f64 / WIDTH as f64,
                (i / WIDTH) as f64 / HEIGHT as f64,
                strength,
            );
            std::array::from_fn(|c| (light[c] * g[c]) as f32)
        })
        .collect();
    SourceImage {
        width: WIDTH,
        height: HEIGHT,
        data,
        to_melissa: color::to_f32(&color::mat_inv(&CAMERA_MIX)),
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: Default::default(),
    }
}
