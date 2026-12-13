use crate::engine::settings::Settings;
use crate::session::EditSection as Section;

#[test]
fn sections_mark_and_reset_only_their_own_fields() {
    let r = Settings::default();
    let mut s = r.clone();
    assert!(!Section::Colour.modified(&s, &r));
    s.lut_strength = 60.0;
    s.brightness = 12.0;
    assert!(Section::Colour.modified(&s, &r));
    assert!(Section::Tone.modified(&s, &r));
    Section::Colour.reset(&mut s, &r);
    assert!(!Section::Colour.modified(&s, &r));
    assert_eq!(s.brightness, 12.0, "other sections keep their edits");
    assert!(Section::Tone.modified(&s, &r));
}
