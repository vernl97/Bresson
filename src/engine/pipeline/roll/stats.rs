pub(crate) fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Indices of outliers in `v`: further from the median than 3.5 robust
/// standard deviations (1.4826 · MAD), and at least `floor` away.
pub(super) fn outliers(v: &[f64], floor: f64) -> Vec<usize> {
    let m = median(v.to_vec());
    let mad = median(v.iter().map(|x| (x - m).abs()).collect());
    let limit = (3.5 * 1.4826 * mad).max(floor);
    (0..v.len()).filter(|&i| (v[i] - m).abs() > limit).collect()
}
