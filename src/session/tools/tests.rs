use super::crop::*;
use crate::engine::decode::SourceImage;
use crate::engine::settings::{CropAspect, Settings};

fn source(width: usize, height: usize) -> SourceImage {
    SourceImage {
        width,
        height,
        data: Vec::new(),
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: Default::default(),
    }
}

fn sample() -> CropEdit {
    CropEdit {
        insets: [10.0, 12.0, 30.0, 8.0],
        angle: 0.0,
        aspect: CropAspect::Free,
        locked_aspect: CropAspect::Original,
        swapped: false,
        rotation: 0,
        flip_h: false,
        drag: None,
        level: Level::Off,
        straightening: false,
    }
}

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

#[test]
fn from_settings_copies_fields_and_detects_swapped() {
    let s = Settings {
        crop: [10.0, 12.0, 30.0, 8.0],
        straighten: 2.5,
        crop_aspect: CropAspect::Free,
        rotation: 2,
        flip_h: true,
        ..Default::default()
    };
    let c = CropEdit::from_settings(&s, None);
    assert_eq!(c.insets, s.crop);
    assert_eq!(c.angle, 2.5);
    assert_eq!(c.aspect, CropAspect::Free);
    assert_eq!(c.locked_aspect, CropAspect::Original);
    assert!(!c.swapped);
    assert_eq!(c.rotation, 2);
    assert!(c.flip_h);
    assert_eq!(c.drag, None);
    assert_eq!(c.level, Level::Off);
    assert!(!c.straightening);

    let s = Settings {
        crop_aspect: CropAspect::Square,
        ..Default::default()
    };
    assert_eq!(
        CropEdit::from_settings(&s, None).locked_aspect,
        CropAspect::Square
    );

    let src = source(3000, 2000);
    let frame = frame_aspect(&src, 0);
    let s = Settings {
        crop: [30.0, 10.0, 30.0, 10.0],
        crop_aspect: CropAspect::TwoThree,
        ..Default::default()
    };
    let c = CropEdit::from_settings(&s, Some(&src));
    assert!(c.swapped);
    assert_eq!(c.ratio(frame), Some(2.0 / 3.0));
    let shape = (100.0 - c.insets[0] - c.insets[2]) * frame / (100.0 - c.insets[1] - c.insets[3]);
    assert!((shape - 2.0 / 3.0).abs() < 1e-3, "{shape} {:?}", c.insets);

    let s = Settings {
        crop: [10.0, 30.0, 10.0, 30.0],
        crop_aspect: CropAspect::TwoThree,
        ..Default::default()
    };
    let c = CropEdit::from_settings(&s, Some(&src));
    assert!(!c.swapped);
    assert_eq!(c.ratio(frame), Some(1.5));
}

#[test]
fn transform_turns_flips_and_fits() {
    let mut c = sample();
    c.transform(Some(true), None);
    assert_eq!(c.rotation, 1);
    assert_eq!(c.insets, [8.0, 10.0, 12.0, 30.0]);
    c.transform(Some(false), None);
    assert_eq!(c.rotation, 0);
    assert_eq!(c.insets, [10.0, 12.0, 30.0, 8.0]);
    c.transform(None, None);
    assert!(c.flip_h);
    assert_eq!(c.insets, [30.0, 12.0, 10.0, 8.0]);

    let src = source(2000, 1000);
    let mut c = CropEdit {
        insets: [0.0; 4],
        aspect: CropAspect::Square,
        ..sample()
    };
    c.transform(Some(true), Some(&src));
    assert_eq!(c.rotation, 1);
    assert_eq!(c.insets, [0.0, 25.0, 0.0, 25.0]);
}

#[test]
fn apply_to_writes_settings() {
    let mut c = sample();
    c.insets = [1.0, 2.0, 3.0, 4.0];
    c.angle = -3.5;
    c.aspect = CropAspect::Square;
    c.rotation = 3;
    c.flip_h = true;
    let mut s = Settings::default();
    c.apply_to(&mut s);
    assert_eq!(s.crop, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(s.straighten, -3.5);
    assert_eq!(s.crop_aspect, CropAspect::Square);
    assert_eq!(s.rotation, 3);
    assert!(s.flip_h);

    c.swapped = true;
    c.apply_detected([5.0, 6.0, 7.0, 8.0], 1.25);
    assert_eq!(c.insets, [5.0, 6.0, 7.0, 8.0]);
    assert_eq!(c.angle, 1.25);
    assert_eq!(c.aspect, CropAspect::Free);
    assert!(!c.swapped);
}
