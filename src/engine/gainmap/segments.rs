//! JPEG segments and Ultra HDR assembly for the gain map.

use super::{DENOM, GainMeta, ISO_NS, OFFSET, XMP_NS};

/// One APPn segment.
fn segment(marker: u8, payload: &[u8]) -> Vec<u8> {
    let len = payload.len() + 2;
    assert!(len <= u16::MAX as usize, "JPEG segment too long");
    let mut v = vec![0xFF, marker, (len >> 8) as u8, len as u8];
    v.extend_from_slice(payload);
    v
}

fn ns_segment(marker: u8, ns: &[u8], body: &[u8]) -> Vec<u8> {
    segment(marker, &[ns, body].concat())
}

/// Where the leading APPn segments of a JPEG end (after SOI, JFIF, ICC,
/// EXIF): metadata goes there, before the tables.
fn after_app_segments(jpeg: &[u8]) -> usize {
    let mut i = 2;
    while i + 4 <= jpeg.len() && jpeg[i] == 0xFF && (0xE0..=0xEF).contains(&jpeg[i + 1]) {
        i += 2 + u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]) as usize;
    }
    i
}

fn insert(jpeg: &[u8], at: usize, segs: &[&[u8]]) -> Vec<u8> {
    let mut v = Vec::with_capacity(jpeg.len() + segs.iter().map(|s| s.len()).sum::<usize>());
    v.extend_from_slice(&jpeg[..at]);
    for s in segs {
        v.extend_from_slice(s);
    }
    v.extend_from_slice(&jpeg[at..]);
    v
}

fn xmp_primary(gain_len: usize) -> String {
    format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="NLP Studio">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:Container="http://ns.google.com/photos/1.0/container/"
    xmlns:Item="http://ns.google.com/photos/1.0/container/item/"
    xmlns:hdrgm="http://ns.adobe.com/hdr-gain-map/1.0/"
   hdrgm:Version="1.0">
   <Container:Directory>
    <rdf:Seq>
     <rdf:li rdf:parseType="Resource">
      <Container:Item Item:Semantic="Primary" Item:Mime="image/jpeg"/>
     </rdf:li>
     <rdf:li rdf:parseType="Resource">
      <Container:Item Item:Semantic="GainMap" Item:Mime="image/jpeg" Item:Length="{gain_len}"/>
     </rdf:li>
    </rdf:Seq>
   </Container:Directory>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#
    )
}

fn xmp_gain(m: GainMeta) -> String {
    format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="NLP Studio">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:hdrgm="http://ns.adobe.com/hdr-gain-map/1.0/"
   hdrgm:Version="1.0"
   hdrgm:GainMapMin="0"
   hdrgm:GainMapMax="{max:.6}"
   hdrgm:Gamma="1"
   hdrgm:OffsetSDR="{OFFSET:.6}"
   hdrgm:OffsetHDR="{OFFSET:.6}"
   hdrgm:HDRCapacityMin="0"
   hdrgm:HDRCapacityMax="{max:.6}"
   hdrgm:BaseRenditionIsHDR="False"/>
 </rdf:RDF>
</x:xmpmeta>"#,
        max = m.max_log2
    )
}

/// ISO 21496-1 metadata: versions only in the primary image, the full
/// single-channel record (common denominator) in the gain map.
fn iso21496(m: Option<GainMeta>) -> Vec<u8> {
    let mut v = vec![0, 0, 0, 0]; // minimum and writer version 0
    let Some(m) = m else {
        return v;
    };
    let n = |x: f64| (x * DENOM as f64).round() as i32;
    // The gain in the base image's colour space; each value its own
    // numerator and denominator (Apple's ImageIO reads only this form).
    v.push(0x40);
    let mut frac = |num: i32| {
        v.extend_from_slice(&num.to_be_bytes());
        v.extend_from_slice(&DENOM.to_be_bytes());
    };
    frac(0); // base headroom
    frac(n(m.max_log2 as f64)); // alternate headroom
    frac(0); // gain map min
    frac(n(m.max_log2 as f64)); // gain map max
    frac(DENOM as i32); // gamma 1
    frac(n(OFFSET)); // base offset
    frac(n(OFFSET)); // alternate offset
    v
}

/// The MPF APP2 payload: two images, the gain map `offset` bytes after the
/// MPF header's TIFF start.
fn mpf(primary_len: usize, gain_len: usize, offset: usize) -> Vec<u8> {
    let mut v = b"MPF\0MM\0\x2A".to_vec();
    v.extend_from_slice(&8u32.to_be_bytes());
    v.extend_from_slice(&3u16.to_be_bytes());
    let entry = |v: &mut Vec<u8>, tag: u16, ty: u16, count: u32, value: [u8; 4]| {
        v.extend_from_slice(&tag.to_be_bytes());
        v.extend_from_slice(&ty.to_be_bytes());
        v.extend_from_slice(&count.to_be_bytes());
        v.extend_from_slice(&value);
    };
    entry(&mut v, 0xB000, 7, 4, *b"0100");
    entry(&mut v, 0xB001, 4, 1, 2u32.to_be_bytes());
    // MP entries follow the IFD: 8 + 2 + 3·12 + 4.
    entry(&mut v, 0xB002, 7, 32, 50u32.to_be_bytes());
    v.extend_from_slice(&0u32.to_be_bytes());
    for (attr, size, off) in [(0x0003_0000u32, primary_len, 0), (0, gain_len, offset)] {
        v.extend_from_slice(&attr.to_be_bytes());
        v.extend_from_slice(&(size as u32).to_be_bytes());
        v.extend_from_slice(&(off as u32).to_be_bytes());
        v.extend_from_slice(&[0; 4]);
    }
    v
}

/// The Ultra HDR file of an encoded SDR JPEG and its encoded gain map.
pub fn assemble(primary: &[u8], gain: &[u8], meta: GainMeta) -> Vec<u8> {
    let gain = insert(
        gain,
        after_app_segments(gain),
        &[
            &ns_segment(0xE1, XMP_NS, xmp_gain(meta).as_bytes()),
            &ns_segment(0xE2, ISO_NS, &iso21496(Some(meta))),
        ],
    );
    let xmp = ns_segment(0xE1, XMP_NS, xmp_primary(gain.len()).as_bytes());
    let iso = ns_segment(0xE2, ISO_NS, &iso21496(None));
    let mpf_len = segment(0xE2, &mpf(0, 0, 0)).len();
    let at = after_app_segments(primary);
    let primary_len = primary.len() + xmp.len() + iso.len() + mpf_len;
    // The MPF offsets count from its TIFF header, after FF E2, length and "MPF\0".
    let tiff = at + xmp.len() + iso.len() + 8;
    let mpf = segment(0xE2, &mpf(primary_len, gain.len(), primary_len - tiff));
    let mut out = insert(primary, at, &[&xmp, &iso, &mpf]);
    debug_assert_eq!(out.len(), primary_len);
    out.extend_from_slice(&gain);
    out
}
