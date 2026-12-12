//! Roll-level geometry: the shapes the frames of a roll share, and how a
//! single detection settles against them.

use super::super::decode::SourceImage;
use super::super::settings::Settings;
use super::{Detected, MAX_ANGLE};

/// Fewest frames of a roll whose geometry makes a roll crop.
const ROLL_FRAMES: usize = 3;
/// How far (percent) a frame's detected side may lie from the roll's before
/// the detection counts as implausible.
pub(super) const ROLL_DEVIATION: f32 = 10.0;
/// How far (percent) past the median a side still counts towards
/// [`RollGeometry::widest`]; wider is a stray detection.
const WIDEST_OVER_MEDIAN: f32 = 4.0;

/// The geometry frames of one roll share.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RollGeometry {
    /// The median of the frames' sides and angle.
    pub median: Detected,
    /// Each side's widest plausible inset. Film can lie either way round in
    /// the holder, so the wide rebate of the sprocket edge may be on either
    /// side, and only the widest inset is sure to clear it.
    pub widest: [f32; 4],
}

/// The geometry of a roll's frames, by shape: portrait and landscape frames
/// lie differently in the holder, so one's sides say little about the other's.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RollShapes {
    portrait: Option<RollGeometry>,
    landscape: Option<RollGeometry>,
    all: Option<RollGeometry>,
}

impl RollShapes {
    /// The geometry for a frame of this shape: its own shape's, or the whole
    /// roll's where too few frames have that shape.
    pub fn of(&self, landscape: bool) -> Option<RollGeometry> {
        let own = if landscape {
            self.landscape
        } else {
            self.portrait
        };
        own.or(self.all)
    }
}

/// Whether the frame is wider than tall after its quarter turns.
pub fn is_landscape(src: &SourceImage, s: &Settings) -> bool {
    (src.width >= src.height) != (s.rotation % 2 == 1)
}

/// Pool `(landscape, geometry)` of a roll's frames.
pub fn roll_shapes(frames: impl Iterator<Item = (bool, Detected)>) -> RollShapes {
    let (mut wide, mut tall) = (Vec::new(), Vec::new());
    for (landscape, d) in frames {
        if landscape {
            wide.push(d)
        } else {
            tall.push(d)
        }
    }
    let all: Vec<Detected> = tall.iter().chain(&wide).copied().collect();
    RollShapes {
        portrait: roll_geometry(&tall),
        landscape: roll_geometry(&wide),
        all: roll_geometry(&all),
    }
}

/// What `frames` share: a scanner holds every frame in about the same place.
/// `None` with fewer than [`ROLL_FRAMES`] frames.
pub fn roll_geometry(frames: &[Detected]) -> Option<RollGeometry> {
    if frames.len() < ROLL_FRAMES {
        return None;
    }
    let median = |f: &dyn Fn(&Detected) -> f32| {
        let mut v: Vec<f32> = frames.iter().map(f).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    let crop: [f32; 4] = std::array::from_fn(|k| median(&|d| d.crop[k]));
    let widest = std::array::from_fn(|k| {
        frames
            .iter()
            .map(|d| d.crop[k])
            .filter(|v| *v <= crop[k] + WIDEST_OVER_MEDIAN)
            .fold(crop[k], f32::max)
    });
    Some(RollGeometry {
        median: Detected {
            crop,
            straighten: median(&|d| d.straighten),
        },
        widest,
    })
}

/// A frame's detection, with the roll's geometry on the sides where it found
/// something far from the rest, or everywhere if it found nothing. On a night
/// scene most of the image is as clear as the base, so the rebate's edge
/// disappears into it; those sides take the roll's widest inset, because a
/// little less picture is better than a bright strip of rebate.
pub fn settle(found: Option<Detected>, roll: Option<RollGeometry>) -> Option<Detected> {
    let Some(r) = roll else { return found };
    let Some(d) = found else {
        return Some(Detected {
            crop: r.widest,
            straighten: r.median.straighten,
        });
    };
    let far = |k: usize| (d.crop[k] - r.median.crop[k]).abs() > ROLL_DEVIATION;
    if !(0..4).any(far) {
        return Some(d);
    }
    Some(Detected {
        crop: std::array::from_fn(|k| if far(k) { r.widest[k] } else { d.crop[k] }),
        straighten: r.median.straighten,
    })
}

/// Shrink `insets` (percent, [l, t, r, b]) around their centre to the crop
/// ratio `ratio` (width : height in pixels) of a frame of aspect `frame`.
pub fn fit_aspect(insets: [f32; 4], frame: f32, ratio: f32) -> [f32; 4] {
    let [l, t, r, b] = insets;
    let (w, h) = (100.0 - l - r, 100.0 - t - b);
    // Width per height in percent units.
    let k = ratio / frame;
    let (nw, nh) = if w / h > k { (h * k, h) } else { (w, w / k) };
    let (cx, cy) = (l + w / 2.0, t + h / 2.0);
    [
        cx - nw / 2.0,
        cy - nh / 2.0,
        100.0 - cx - nw / 2.0,
        100.0 - cy - nh / 2.0,
    ]
}

/// Straighten angle in degrees, from line fits through the frame's edges.
pub(super) fn angle(mask: &[bool], w: usize, h: usize) -> f32 {
    let mut angles = Vec::new();
    // Left/right edges: x as a function of y. Top/bottom: y as a function of x.
    for (horizontal_edge, rev) in [(false, false), (false, true), (true, false), (true, true)] {
        let (n, len) = if horizontal_edge { (w, h) } else { (h, w) };
        let at = |i: usize, j: usize| {
            let j = if rev { len - 1 - j } else { j };
            if horizontal_edge {
                mask[j * w + i]
            } else {
                mask[i * w + j]
            }
        };
        let mut pts = Vec::new();
        for i in n * 3 / 10..n * 7 / 10 {
            let lim = len * 2 / 5;
            if let Some(e) = (1..lim).find(|&j| (j..j + 3).all(|k| !at(i, k)))
                && at(i, 0)
            {
                let e = if rev { (len - e) as f32 } else { e as f32 };
                pts.push((i as f32, e));
            }
        }
        if pts.len() < (n * 4 / 10) / 3 {
            continue;
        }
        let Some((slope, rms)) = fit(&pts) else {
            continue;
        };
        if rms > 1.5 {
            continue;
        }
        let a = slope.atan().to_degrees();
        // `decode::straighten` turns a vertical edge with dx/dy = tan θ upright,
        // and a horizontal one with dy/dx = −tan θ.
        angles.push(if horizontal_edge { -a } else { a });
    }
    if angles.is_empty() {
        return 0.0;
    }
    angles.sort_by(|a, b| a.total_cmp(b));
    let a = angles[angles.len() / 2];
    if a.abs() < 0.1 || a.abs() > MAX_ANGLE {
        0.0
    } else {
        (a * 100.0).round() / 100.0
    }
}

/// Least-squares line through `pts`: (slope, rms residual).
fn fit(pts: &[(f32, f32)]) -> Option<(f32, f32)> {
    let n = pts.len() as f32;
    let (mx, my) = pts
        .iter()
        .fold((0.0, 0.0), |(a, b), p| (a + p.0 / n, b + p.1 / n));
    let sxx: f32 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    if sxx <= 0.0 {
        return None;
    }
    let sxy: f32 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let b = sxy / sxx;
    let rms = (pts
        .iter()
        .map(|p| (p.1 - (my + b * (p.0 - mx))).powi(2))
        .sum::<f32>()
        / n)
        .sqrt();
    Some((b, rms))
}
