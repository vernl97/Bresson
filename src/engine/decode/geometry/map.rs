use super::transform::straightened_size;

/// Where [`super::chain::geometry`] puts a source pixel, and back. Coordinates
/// are in pixels, a pixel's centre at its index, and geometry never resamples,
/// so one source pixel stays one output pixel in size.
#[derive(Debug, Clone, Copy)]
pub struct GeometryMap {
    src: (f32, f32),
    rotation: u8,
    flip_h: bool,
    /// Size after the quarter turns.
    turned: (f32, f32),
    /// Cosine and sine of the fine rotation.
    angle: Option<(f32, f32)>,
    /// Size after straightening.
    straight: (f32, f32),
    offset: (f32, f32),
    /// The size [`super::chain::geometry`] returns.
    pub out: (usize, usize),
}

impl GeometryMap {
    pub fn new(
        w: usize,
        h: usize,
        rotation: u8,
        flip_h: bool,
        straighten_deg: f32,
        insets: [f32; 4],
    ) -> Self {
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
        // As `crop` works them out.
        let inset = |v: f32, size: usize| ((v.clamp(0.0, 45.0) / 100.0) * size as f32) as usize;
        let (l, t) = (inset(insets[0], sw), inset(insets[1], sh));
        let (r, b) = (inset(insets[2], sw), inset(insets[3], sh));
        Self {
            src: (w as f32, h as f32),
            rotation,
            flip_h,
            turned: (tw as f32, th as f32),
            angle,
            straight: (sw as f32, sh as f32),
            offset: (l as f32, t as f32),
            out: (
                sw.saturating_sub(l + r).max(1),
                sh.saturating_sub(t + b).max(1),
            ),
        }
    }

    /// Source pixel to output pixel.
    pub fn to_view(self, x: f32, y: f32) -> (f32, f32) {
        let (w, h) = self.src;
        let (mut x, mut y) = match self.rotation {
            1 => (h - 1.0 - y, x),
            2 => (w - 1.0 - x, h - 1.0 - y),
            3 => (y, w - 1.0 - x),
            _ => (x, y),
        };
        if self.flip_h {
            x = self.turned.0 - 1.0 - x;
        }
        if let Some((c, s)) = self.angle {
            let (sx, sy) = (
                x - (self.turned.0 - 1.0) / 2.0,
                y - (self.turned.1 - 1.0) / 2.0,
            );
            x = (self.straight.0 - 1.0) / 2.0 + sx * c - sy * s;
            y = (self.straight.1 - 1.0) / 2.0 + sx * s + sy * c;
        }
        (x - self.offset.0, y - self.offset.1)
    }

    /// Output pixel to source pixel.
    pub fn to_source(self, x: f32, y: f32) -> (f32, f32) {
        let (mut x, mut y) = (x + self.offset.0, y + self.offset.1);
        if let Some((c, s)) = self.angle {
            let (dx, dy) = (
                x - (self.straight.0 - 1.0) / 2.0,
                y - (self.straight.1 - 1.0) / 2.0,
            );
            x = (self.turned.0 - 1.0) / 2.0 + dx * c + dy * s;
            y = (self.turned.1 - 1.0) / 2.0 - dx * s + dy * c;
        }
        if self.flip_h {
            x = self.turned.0 - 1.0 - x;
        }
        let (w, h) = self.src;
        match self.rotation {
            1 => (y, h - 1.0 - x),
            2 => (w - 1.0 - x, h - 1.0 - y),
            3 => (w - 1.0 - y, x),
            _ => (x, y),
        }
    }
}
