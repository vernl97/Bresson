use super::*;

#[test]
fn dragging_keeps_the_ratio_and_the_anchor() {
    let k = 1.5;
    for h in [
        Handle::TL,
        Handle::BR,
        Handle::L,
        Handle::R,
        Handle::T,
        Handle::B,
    ] {
        let mut ins = [10.0, 12.0, 30.0, 8.0];
        match h {
            Handle::TL | Handle::L => ins[0] = 3.0,
            Handle::BR | Handle::R => ins[2] = 20.0,
            Handle::T => ins[1] = 4.0,
            _ => ins[3] = 2.0,
        }
        lock_aspect(&mut ins, h, k);
        let (w, hh) = (100.0 - ins[0] - ins[2], 100.0 - ins[1] - ins[3]);
        assert!((w / hh - k).abs() < 1e-3, "{h:?} {ins:?}");
        assert!(ins.iter().all(|v| *v >= -1e-3), "{h:?} {ins:?}");
    }
}
