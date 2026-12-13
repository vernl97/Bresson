/// Middle of `v` (in the sorted order `sort_by(f64::total_cmp)` gives),
/// reordering `v` in place by selection instead of sorting it.
fn median_in_place(v: &mut [f64]) -> f64 {
    let n = v.len();
    if n == 0 {
        return 0.0;
    }
    let mid = n / 2;
    let (left, &mut hi, _) = v.select_nth_unstable_by(mid, f64::total_cmp);
    if n % 2 == 1 {
        hi
    } else {
        // `left` holds the sorted order's first `mid` values; its largest is
        // the element before `hi`.
        let lo = left.iter().copied().max_by(f64::total_cmp).unwrap();
        (lo + hi) / 2.0
    }
}

pub(crate) fn median(mut v: Vec<f64>) -> f64 {
    median_in_place(&mut v)
}

/// Indices of outliers in `v`: further from the median than 3.5 robust
/// standard deviations (1.4826 · MAD), and at least `floor` away.
pub(super) fn outliers(v: &[f64], floor: f64) -> Vec<usize> {
    let m = median(v.to_vec());
    let mad = median(v.iter().map(|x| (x - m).abs()).collect());
    let limit = (3.5 * 1.4826 * mad).max(floor);
    (0..v.len()).filter(|&i| (v[i] - m).abs() > limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sort-based median this replaced; the selection must match it
    /// exactly, including for even lengths, ties, NaN and ±0.
    fn reference(v: &[f64]) -> f64 {
        if v.is_empty() {
            return 0.0;
        }
        let mut s = v.to_vec();
        s.sort_by(f64::total_cmp);
        let n = s.len();
        if n % 2 == 1 {
            s[n / 2]
        } else {
            (s[n / 2 - 1] + s[n / 2]) / 2.0
        }
    }

    #[test]
    fn median_matches_the_sorted_middle() {
        // Small deterministic LCG, so the test needs no dependency.
        let mut state = 0x9e37_79b9u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f64 / (1u32 << 24) as f64 * 10.0 - 5.0
        };
        for n in 0..24usize {
            let v: Vec<f64> = (0..n).map(|_| next()).collect();
            assert_eq!(
                median(v.clone()).to_bits(),
                reference(&v).to_bits(),
                "n {n}"
            );
        }
        for v in [
            vec![f64::NAN, 1.0, -0.0, 2.0, -1.0],
            vec![2.0, f64::NAN, 2.0, f64::NAN],
            vec![0.5; 7],
            vec![-0.0, 0.0],
        ] {
            assert_eq!(
                median(v.clone()).to_bits(),
                reference(&v).to_bits(),
                "{v:?}"
            );
        }
    }
}
