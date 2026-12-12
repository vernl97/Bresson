//! Loading of retired settings fields: old sidecars fold their point
//! sliders into Whites and Blacks.

/// Folds the retired White point / Black point of stored settings JSON into
/// Whites and Blacks. Both pairs are straight lines on the normalised tone,
/// so the print stays exactly the same. Glow and Fade add to Whites and Blacks
/// in the curve and are taken back out here. The result can lie beyond the
/// sliders' travel, which is kept until the slider is moved.
pub fn fold_point_sliders(settings: &mut serde_json::Value) {
    let Some(o) = settings.as_object_mut() else {
        return;
    };
    let mut take = |k: &str| o.remove(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let (wc, bc) = (take("white_clip"), take("black_clip"));
    if wc == 0.0 && bc == 0.0 {
        return;
    }
    let get = |k: &str| o.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let (glow, fade) = (get("glow"), get("fade"));
    let (whites, blacks) = (get("whites") - glow, get("blacks") + fade);
    let (b, w) = (bc * 0.006, wc * 0.006);
    let d = (1.0 - b - w).max(1e-3);
    // The old curve: x -> (x - b) / d, then slope * x + 0.004 * blacks.
    let slope = 1.0 + whites * 0.006 - blacks * 0.004;
    let new_blacks = (0.004 * blacks - slope * b / d) / 0.004;
    let new_whites = (slope / d - 1.0 + 0.004 * new_blacks) / 0.006;
    o.insert("whites".into(), (new_whites + glow).into());
    o.insert("blacks".into(), (new_blacks - fade).into());
}
