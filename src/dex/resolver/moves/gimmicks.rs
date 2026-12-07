//! What the generation's gimmicks make of a move: its Z-Move and Max Move data, and the marks of
//! a move that is one (DESIGN.md §44.1, §44.4).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::data::MoveSnapshot;
use crate::dex::model::{MoveCategory, MultiHit};
use crate::dex::types::PokemonType;
use crate::rules::GenerationCapabilities;

use super::effect_tables;

/// The `isZ` / `isMax` marks (DESIGN.md §44.4): a move that *is* a Z-Move or a Max Move. Both
/// are ordinary, executable moves — the crystal or the Dynamax that produces one is the
/// mechanic — so they are data, not an unsupported reason. `isZ` names the Z-Crystal the move
/// belongs to (Showdown writes the item's id there).
pub(super) fn gimmick_marks(
    items: &BTreeMap<String, crate::ids::ItemId>,
    other: &mut BTreeMap<String, Value>,
    unsupported: &mut Vec<String>,
) -> (Option<crate::ids::ItemId>, bool) {
    let crystal = match other.remove("isZ") {
        None => None,
        Some(Value::String(name)) => match items.get(&name).copied() {
            // A Z-Move's own data names the crystal it belongs to; the generic 18 all point at
            // their type's crystal, so the data is what identifies them.
            Some(item) => Some(item),
            None => {
                unsupported.push(format!("mechanic:isZ:{name}"));
                None
            }
        },
        Some(other_value) => {
            unsupported.push(format!("mechanic:isZ:{other_value}"));
            None
        }
    };
    let is_max = match other.remove("isMax") {
        None => false,
        // `true` for the generic Max Moves, a species' name for a G-Max move (unsupported: the
        // dex snapshots do not carry them, DESIGN.md §44.5).
        Some(Value::Bool(true)) => true,
        Some(Value::String(species)) => {
            unsupported.push(format!("mechanic:isMax:{species}"));
            false
        }
        Some(other_value) => {
            unsupported.push(format!("mechanic:isMax:{other_value}"));
            false
        }
    };
    (crystal, is_max)
}

/// What the generation's gimmicks make of the move (DESIGN.md §44.1): its Z-Move's power or its
/// status Z version's extra effect (Gen 7), its Max Move's power (Gen 8). A Z-Move, a Max Move
/// and Struggle have neither (Showdown `dex-moves.mjs`).
#[allow(clippy::too_many_arguments)]
pub(super) fn gimmick_data(
    snapshot: &MoveSnapshot,
    capabilities: &GenerationCapabilities,
    category: MoveCategory,
    move_type: PokemonType,
    multi_hit: MultiHit,
    is_z: bool,
    is_max: bool,
    unsupported: &mut Vec<String>,
) -> (Option<u16>, Option<crate::dex::ZStatusEffect>, Option<u16>) {
    let converts = !is_z && !is_max && snapshot.id != "struggle";
    let damaging = converts && category != MoveCategory::Status;
    let declared = snapshot.z_move.as_ref();
    let z_power = (capabilities.z_move && damaging).then(|| {
        declared
            .and_then(|z| z.base_power)
            .unwrap_or_else(|| crate::dex::z_move_power(snapshot.bp, multi_hit))
    });
    let z_status = match declared {
        Some(z) if capabilities.z_move && converts && category == MoveCategory::Status => {
            if let Some(boosts) = &z.boost {
                let stages: Option<Vec<_>> = boosts
                    .iter()
                    .map(|(stat, amount)| {
                        effect_tables::parse_stat(stat).map(|stat| (stat, *amount))
                    })
                    .collect();
                match stages {
                    Some(stages) => Some(crate::dex::ZStatusEffect::Boosts(stages)),
                    None => {
                        unsupported.push(format!("zMove:boost:{boosts:?}"));
                        None
                    }
                }
            } else if let Some(effect) = &z.effect {
                let parsed = crate::dex::ZStatusEffect::from_effect(effect);
                if parsed.is_none() {
                    unsupported.push(format!("zMove:effect:{effect}"));
                }
                parsed
            } else {
                None
            }
        }
        _ => None,
    };
    let max_power = (capabilities.dynamax && damaging).then(|| {
        snapshot.max_move.map_or_else(
            || crate::dex::max_move_power(move_type, snapshot.bp),
            |max| max.base_power,
        )
    });
    (z_power, z_status, max_power)
}
