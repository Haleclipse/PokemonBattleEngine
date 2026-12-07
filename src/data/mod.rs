//! Canonical per-generation dex snapshots.
//!
//! `data/dex/gen{1..9}.json` are exported from `@pkmn/data` (the Showdown Dex) by
//! `tools/oracle-node/src/export-dex.mjs` and committed to the repository. They are the single
//! source of static data: `ResolvedDex` and `TypeChart` are built from them, and every
//! `MoveId` / `AbilityId` / `ItemId` / `SpeciesId` comes from `data/dex/ids.json` (rules in
//! data/dex/README.md; assigned once and never renumbered). Regenerating snapshots is an
//! explicit, reviewable change tied to a provenance bump (TESTING.md §8).
//!
//! The snapshots are embedded at compile time so the engine has no runtime file dependency;
//! each generation is parsed lazily, once per process, on first use.
mod embedded;
mod ids;
mod model;

pub use embedded::{raw, snapshot};
pub use ids::{to_id, with_id};
pub use model::{
    AbilitySnapshot, BaseStatsSnapshot, DexSnapshot, EffectSnapshot, GenderSnapshot, ItemSnapshot,
    MaxMoveSnapshot, MoveSnapshot, SnapshotProvenance, SpeciesSnapshot, TypeSnapshot,
    ZMoveSnapshot,
};

#[cfg(test)]
mod tests {
    use super::{to_id, with_id};

    #[test]
    fn with_id_is_to_id() {
        let long = "Aa-".repeat(40);
        for name in [
            "Power-Up Punch",
            "powerUpPunch",
            "Flabébé",
            "Nidoran♀",
            "",
            long.as_str(),
        ] {
            assert_eq!(with_id(name, str::to_owned), to_id(name));
        }
    }
}
