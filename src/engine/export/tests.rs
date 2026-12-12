use super::exif::parse_rational;
use super::*;

#[test]
fn exif_is_well_formed() {
    let m = FilmMetadata {
        camera_make: "Leica".into(),
        camera_model: "M6".into(),
        film_stock: "Portra 400".into(),
        film_iso: "400".into(),
        shutter_speed: "1/125".into(),
        aperture: "f/2.8".into(),
        ..Default::default()
    };
    let e = build_exif(&m);
    assert_eq!(&e[..4], b"II*\0");
    assert!(e.windows(5).any(|w| w == b"Leica"));
    assert_eq!(parse_rational("1/125"), Some((1000, 125000)));
    assert_eq!(parse_rational("f/2.8"), Some((2800, 1000)));
}

#[test]
fn name_template_tokens() {
    let src = Path::new("/scans/roll7/raw0070.dng");
    let meta = FilmMetadata {
        film_stock: "Portra 400".into(),
        film_iso: "400".into(),
        ..Default::default()
    };
    let ctx = NameCtx { n: 7, meta: &meta };
    let name = |t: &str| {
        let ex = ExportSettings {
            name_template: t.into(),
            ..Default::default()
        };
        file_name(src, &ex, &ctx)
    };
    assert_eq!(name("{name}{suffix}"), "raw0070-positive.jpg");
    assert_eq!(name("{stock}_{n:03}"), "Portra 400_007.jpg");
    assert_eq!(name("roll {n} iso{iso}"), "roll 7 iso400.jpg");
    assert_eq!(name("{name}/{what}"), "raw0070-{what}.jpg");
    assert_eq!(
        name("{name"),
        "{name.jpg",
        "unterminated tokens stay as typed"
    );
    // Empty tokens fall back to the source name.
    let none = FilmMetadata::default();
    let ex = ExportSettings {
        name_template: "{stock}_".into(),
        ..Default::default()
    };
    assert_eq!(
        file_name(src, &ex, &NameCtx { n: 1, meta: &none }),
        "raw0070.jpg"
    );
}

#[test]
fn batch_names_never_collide() {
    let meta = FilmMetadata::default();
    let ex = ExportSettings {
        name_template: "roll".into(),
        output_dir: Some(PathBuf::from("/out")),
        ..Default::default()
    };
    let (a, b, c) = (
        Path::new("/s/a.dng"),
        Path::new("/s/b.dng"),
        Path::new("/s/c.dng"),
    );
    let p = batch_paths(&[(a, &meta), (b, &meta), (c, &meta)], &ex);
    let names: Vec<_> = p
        .iter()
        .map(|p| p.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(names, ["roll.jpg", "roll-2.jpg", "roll-3.jpg"]);
}

#[test]
fn file_date_is_a_calendar_date() {
    let d = file_date(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("Cargo.toml")
            .as_path(),
    )
    .unwrap();
    assert_eq!(d.len(), 10);
    assert!(d.starts_with("20"), "{d}");
}

#[test]
fn output_path_uses_custom_output_dir() {
    let src = Path::new("/path/to/scans/test-01.nef");
    let ex = ExportSettings {
        format: ExportFormat::Jpeg,
        suffix: "-positive".into(),
        output_dir: Some(PathBuf::from("/Users/abe/Pictures/ExportDir")),
        ..Default::default()
    };

    let meta = FilmMetadata::default();
    let p = output_path(src, &ex, &NameCtx { n: 1, meta: &meta });
    assert_eq!(
        p,
        PathBuf::from("/Users/abe/Pictures/ExportDir/test-01-positive.jpg")
    );
}

#[test]
fn output_path_defaults_when_output_dir_none() {
    let src = Path::new("/path/to/scans/test-01.nef");
    let ex = ExportSettings {
        format: ExportFormat::Tiff,
        placement: Placement::Subfolder,
        subfolder: "Positives".into(),
        suffix: "-positive".into(),
        output_dir: None,
        ..Default::default()
    };

    let meta = FilmMetadata::default();
    let p = output_path(src, &ex, &NameCtx { n: 1, meta: &meta });
    assert_eq!(
        p,
        PathBuf::from("/path/to/scans/Positives/test-01-positive.tif")
    );
}
