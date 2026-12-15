use rayon::prelude::*;

use crate::engine::decode::SourceImage;
use crate::engine::settings::Settings;

// ---- film base -------------------------------------------------------------------

/// Source values at or above this are clipped: light past the film, or a
/// rebate exposed past the sensor's white. Neither is the base's colour.
pub(super) const BASE_CLIP: f32 = 0.98;

/// Brightness bins the film-base histogram counts pixel sums into: 4096 steps
/// over `[0.0, 3.0)`, the range three channels just under [`BASE_CLIP`] span.
const BINS: usize = 4096;
/// Bin of a sum below 0.0.
const BIN_NEG: usize = 0;
/// Bin of a sum at or above 3.0 (a pixel only the unfiltered fallback sees).
const BIN_HIGH: usize = BINS + 1;
/// Bin of a NaN sum: only the unfiltered fallback can reach it, and it sends
/// the estimate down the exact route.
const BIN_NAN: usize = BINS + 2;
/// Every bin, the negative end included.
const HIST_BINS: usize = BIN_NAN + 1;
/// Pixels per task in the histogram passes. Large enough to keep the
/// per-chunk histogram/vec allocations negligible on 16 MP frames and for
/// rayon's work stealing to balance the chunks.
const SCAN_CHUNK: usize = 65_536;

/// The bin a summed pixel falls in. Monotone in the sum, so a run of bins is a
/// contiguous run of the sums in sorted order; sums that compare equal
/// (`-0.0` and `0.0`) share a bin.
#[inline]
fn sum_bin(s: f32) -> usize {
    // Bins per unit of sum.
    const SCALE: f32 = BINS as f32 / 3.0;
    if s.is_nan() {
        BIN_NAN
    } else if s < 0.0 {
        BIN_NEG
    } else if s < 3.0 {
        1 + ((s * SCALE) as usize).min(BINS - 1)
    } else {
        BIN_HIGH
    }
}

/// A pixel's sum and index packed into one `u64` whose plain integer order is
/// exactly the order the estimate sorts by: the sum's bits mapped to preserve
/// their order (so the band is selected and sorted with integer compares), and
/// the index in the low half for the tie-break. `-0.0` is folded onto `0.0`,
/// which the comparison treats as equal and orders by index.
///
/// The index has to fit in 32 bits, which a frame of 12 bytes per pixel cannot
/// exceed.
#[inline]
fn sum_key(s: f32, i: usize) -> u64 {
    let bits = (s + 0.0).to_bits();
    // Negative values keep their order by their inverted bits, which puts them
    // below every positive one.
    let ordered = if (bits as i32) < 0 {
        !bits
    } else {
        bits ^ 0x8000_0000
    };
    ((ordered as u64) << 32) | i as u64
}

/// The index [`sum_key`] packed.
#[inline]
fn key_index(key: u64) -> usize {
    (key & 0xffff_ffff) as usize
}

/// One chunk's worth of the first pass: how many pixel sums fell in each bin.
///
/// The bins live on the heap because the accumulator is moved through rayon's
/// work splitting, and a 32 KB value copied at every split overflows a worker
/// thread's stack.
struct Hist {
    bins: Box<[u32; HIST_BINS]>,
    /// Whether a counted sum was NaN, which breaks the bins' order.
    nan: bool,
}

impl Hist {
    fn new() -> Self {
        Self {
            bins: Box::new([0; HIST_BINS]),
            nan: false,
        }
    }

    /// Count one pixel; `FILTERED` leaves the clipped ones out.
    #[inline]
    fn add<const FILTERED: bool>(&mut self, p: &[f32; 3]) {
        if FILTERED && !(p[0] < BASE_CLIP && p[1] < BASE_CLIP && p[2] < BASE_CLIP) {
            return;
        }
        let s = p[0] + p[1] + p[2];
        self.bins[sum_bin(s)] += 1;
        // The clip filter cannot pass a NaN sum (a NaN channel always fails
        // it), so only the unfiltered pass has to look for one.
        if !FILTERED {
            self.nan |= s.is_nan();
        }
    }

    /// Pixels counted: the bins hold small integers, so their sum is the count.
    fn count(&self) -> usize {
        self.bins.iter().map(|&c| c as usize).sum()
    }

    /// Counts are integers, so the order the chunks merge in never matters.
    fn merge(mut self, other: Self) -> Self {
        for (a, b) in self.bins.iter_mut().zip(other.bins.iter()) {
            *a += b;
        }
        self.nan |= other.nan;
        self
    }
}

/// `d`'s pixel sums, binned; `FILTERED` leaves the clipped ones out.
fn histogram<const FILTERED: bool>(d: &[[f32; 3]]) -> Hist {
    d.par_chunks(SCAN_CHUNK)
        .fold(Hist::new, |mut hist, chunk| {
            for p in chunk {
                hist.add::<FILTERED>(p);
            }
            hist
        })
        .reduce(Hist::new, Hist::merge)
}

/// The first and last bin the ranks `lo..hi` of the sorted sums span, and how
/// many sums are ordered before the first of them.
fn band_bins(hist: &Hist, lo: usize, hi: usize) -> (usize, usize, usize) {
    let (mut before, mut first) = (0, None);
    let mut last = HIST_BINS - 1;
    for (b, &count) in hist.bins.iter().enumerate() {
        let count = count as usize;
        if count == 0 {
            continue;
        }
        if first.is_none() && before + count > lo {
            first = Some((b, before));
        }
        if before + count >= hi {
            last = b;
            break;
        }
        before += count;
    }
    let (b_lo, before) = first.expect("ranks lie inside the counted pixels");
    (b_lo, last, before)
}

/// Average the source pixels of a run of packed keys, in sorted order.
fn average_band(d: &[[f32; 3]], band: &[u64]) -> [f32; 3] {
    let mut acc = [0.0f64; 3];
    for &key in band {
        let i = key_index(key);
        for c in 0..3 {
            acc[c] += d[i][c] as f64;
        }
    }
    let k = band.len() as f64;
    acc.map(|v| ((v / k) as f32).max(1e-4))
}

/// Estimate the film base (brightest, unexposed area) in source space:
/// the average of pixels between the 98.5th and 99.5th brightness percentile,
/// leaving out clipped pixels (unless nearly everything is clipped).
/// Always uses the entire image (uncropped) so that film borders remain
/// available for mask neutralisation even when a crop has been set.
pub fn auto_base(src: &SourceImage, _s: &Settings) -> [f32; 3] {
    let d = &src.data;
    debug_assert!(d.len() < u32::MAX as usize);
    // First pass: count the unclipped pixels per brightness bin. The clipped
    // set is the one that almost always wins; when nearly everything is
    // clipped, it is dropped and the pass repeated over every pixel.
    let mut keep_all = false;
    let mut hist = histogram::<true>(d);
    let mut n = hist.count();
    if n < d.len() / 100 {
        keep_all = true;
        hist = histogram::<false>(d);
        n = hist.count();
    }
    if n == 0 {
        return [1.0; 3];
    }
    if hist.nan {
        // A NaN sum compares equal to everything, so bins no longer follow the
        // sort's order (and the frame is beyond what a scan can produce).
        return auto_base_exact(d);
    }
    // The stable sort this replaces ordered by sum and, on a tie, by original
    // index. Within the band the two orders agree and no ties are left, so
    // only the band's own members have to be compared.
    let lo = ((n as f32 * 0.985) as usize).min(n - 1);
    let hi = ((n as f32 * 0.995) as usize).clamp(lo + 1, n);
    let (b_lo, b_hi, before) = band_bins(&hist, lo, hi);
    // Second pass: keep only the keys in those bins, a percent or two of the
    // frame instead of every pixel, then select the band inside them. The
    // final band is sorted by its unique packed key, so the order chunks are
    // merged in cannot affect the selection or the average.
    let mut band: Vec<u64> = d
        .par_chunks(SCAN_CHUNK)
        .enumerate()
        .fold(Vec::new, |mut keys, (chunk, pixels)| {
            let base = chunk * SCAN_CHUNK;
            keys.reserve(pixels.len() / 8);
            for (k, p) in pixels.iter().enumerate() {
                if !keep_all && (p[0] >= BASE_CLIP || p[1] >= BASE_CLIP || p[2] >= BASE_CLIP) {
                    continue;
                }
                let s = p[0] + p[1] + p[2];
                if (b_lo..=b_hi).contains(&sum_bin(s)) {
                    keys.push(sum_key(s, base + k));
                }
            }
            keys
        })
        .reduce(Vec::new, |mut a, mut b| {
            a.append(&mut b);
            a
        });
    let (off, end) = (lo - before, hi - before);
    band.select_nth_unstable(off);
    if end < band.len() {
        band[off..].select_nth_unstable(end - off - 1);
    }
    band[off..end].sort_unstable();
    average_band(d, &band[off..end])
}

/// [`auto_base`] the slow way, over every pixel: the selection the histogram
/// route reproduces, kept for frames whose sums include a NaN.
fn auto_base_exact(d: &[[f32; 3]]) -> [f32; 3] {
    let keys_where = |keep: &(dyn Fn(&[f32; 3]) -> bool + Sync)| -> Vec<u64> {
        d.par_iter()
            .enumerate()
            .filter(|(_, p)| keep(p))
            .map(|(i, p)| sum_key(p[0] + p[1] + p[2], i))
            .collect()
    };
    let mut keys = keys_where(&|p| p.iter().all(|v| *v < BASE_CLIP));
    if keys.len() < d.len() / 100 {
        keys = keys_where(&|_| true);
    }
    if keys.is_empty() {
        return [1.0; 3];
    }
    let n = keys.len();
    let lo = ((n as f32 * 0.985) as usize).min(n - 1);
    let hi = ((n as f32 * 0.995) as usize).clamp(lo + 1, n);
    keys.select_nth_unstable(lo);
    if hi < n {
        keys[lo..].select_nth_unstable(hi - lo - 1);
    }
    keys[lo..hi].sort_unstable();
    average_band(d, &keys[lo..hi])
}
