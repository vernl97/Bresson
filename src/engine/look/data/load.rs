//! Loading the measured look tables (`assets/looks.json`) into the flat
//! [`LookData`](super::LookData) form the evaluation walks.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

use super::{HUES, LookData, SATS, VALUES};
use crate::engine::settings::Lut;

/// The JSON shape of a look; [`LookData`](super::LookData) is flattened on load.
#[derive(Deserialize)]
struct RawLookData {
    max_amount: f32,
    grey: [[f32; 11]; 3],
    /// `[hue][saturation][value]` → [hue shift, saturation scale, value shift].
    grid: Vec<Vec<Vec<[f32; 3]>>>,
    saturation: [f32; 10],
}

#[derive(Deserialize)]
struct LooksFile {
    looks: HashMap<String, RawLookData>,
}

pub(super) fn looks() -> &'static HashMap<String, LookData> {
    static L: OnceLock<HashMap<String, LookData>> = OnceLock::new();
    L.get_or_init(|| {
        let f: LooksFile = serde_json::from_str(include_str!("../../../../assets/looks.json"))
            .expect("assets/looks.json");
        f.looks
            .into_iter()
            .map(|(name, l)| {
                assert!(
                    l.grid.len() == HUES
                        && l.grid
                            .iter()
                            .all(|h| h.len() == SATS && h.iter().all(|s| s.len() == VALUES)),
                    "look {name}: grid must be {HUES}x{SATS}x{VALUES}"
                );
                let grid = l
                    .grid
                    .iter()
                    .flatten()
                    .flatten()
                    .map(|g| [g[0], g[1], g[2], 0.0])
                    .collect::<Vec<_>>();
                (
                    name,
                    LookData {
                        max_amount: l.max_amount,
                        grey: l.grey,
                        grid: grid.into_boxed_slice().try_into().expect("look grid"),
                        saturation: l.saturation,
                    },
                )
            })
            .collect()
    })
}

pub(in crate::engine::look) fn data(l: Lut) -> Option<&'static LookData> {
    let name = match l {
        Lut::None => return None,
        Lut::Natural => "Natural",
        Lut::Frontier => "Frontier",
        Lut::Crystal => "Crystal",
        Lut::Pakon => "Pakon",
    };
    looks().get(name)
}
