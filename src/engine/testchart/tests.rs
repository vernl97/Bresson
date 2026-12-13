use super::*;

#[test]
fn chart_is_a_plausible_negative() {
    let chart = negative(0.0);
    let px = &chart.src.data;
    let rebate = px[2 * WIDTH + 2];
    // Orange mask: red transmits most, blue least.
    assert!(rebate[0] > rebate[1] && rebate[1] > rebate[2], "{rebate:?}");
    // Every exposed patch is denser (darker) than the rebate.
    for p in &chart.patches {
        assert!(p.pixels.len() > 100);
        let v = px[p.pixels[0]];
        assert!((0..3).all(|c| v[c] < rebate[c]), "{v:?}");
    }
    // White is denser than black on the negative.
    let (white, black) = (
        px[chart.patches[18].pixels[0]],
        px[chart.patches[23].pixels[0]],
    );
    assert!(white[1] < black[1]);
    // Reference colours round-trip through the reflectance model.
    let r = reflectance(COLORCHECKER[21]);
    let lab = color::rgb_to_lab(&PROPHOTO, r);
    assert!(color::delta_e2000(lab, COLORCHECKER[21]) < 0.05);
}
