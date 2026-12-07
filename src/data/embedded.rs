//! The committed `@pkmn/data` snapshots, one per generation, and their parsed form.

use std::sync::OnceLock;

use crate::spec::Generation;

use super::model::DexSnapshot;

// A `static`, not a `const`: a const's 2.7 MB of text is laid down again in every codegen unit
// that reads it, and how the crate's modules fall into units decides how many copies the binary
// carries (R-M11-20 split `state/conditions` and doubled it).
static RAW: [&str; 9] = [
    include_str!("../../data/dex/gen1.json"),
    include_str!("../../data/dex/gen2.json"),
    include_str!("../../data/dex/gen3.json"),
    include_str!("../../data/dex/gen4.json"),
    include_str!("../../data/dex/gen5.json"),
    include_str!("../../data/dex/gen6.json"),
    include_str!("../../data/dex/gen7.json"),
    include_str!("../../data/dex/gen8.json"),
    include_str!("../../data/dex/gen9.json"),
];

pub(super) fn index(generation: Generation) -> usize {
    usize::from(generation.number() - 1)
}

/// Raw snapshot text for a generation; used for fingerprinting.
pub fn raw(generation: Generation) -> &'static str {
    RAW[index(generation)]
}

/// The parsed snapshot for a generation.
pub fn snapshot(generation: Generation) -> &'static DexSnapshot {
    static PARSED: [OnceLock<DexSnapshot>; 9] = [const { OnceLock::new() }; 9];
    PARSED[index(generation)].get_or_init(|| {
        serde_json::from_str(RAW[index(generation)]).unwrap_or_else(|error| {
            panic!(
                "data/dex/gen{}.json is not a valid dex snapshot: {error}",
                generation.number()
            )
        })
    })
}
