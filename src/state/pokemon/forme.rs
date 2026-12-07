//! A Pokémon's formes: the values its set gives each, and what a Transform copies.

use serde::{Deserialize, Serialize};

use crate::dex::PokemonType;
use crate::ids::{AbilityId, PokemonId, SpeciesId};
use crate::state::types::PokemonTypes;

use super::move_slots::MoveSlots;
use super::stats::BattleStats;

/// One forme the Pokémon's species can take (DESIGN.md §43.1), with the values its set gives
/// it — Showdown's `setSpecies` computes them as the forme changes (`spreadModify(
/// species.baseStats, set)`); the team builder computes them once (`dex::build_pokemon`), so a
/// forme change needs no dex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forme {
    #[serde(with = "crate::snapshot::wire")]
    pub species: SpeciesId,
    pub types: PokemonTypes,
    /// The five stored stats the set gives this forme.
    pub stats: BattleStats,
    /// The max HP the set gives this forme (a permanent forme change's `updateMaxHp`).
    pub max_hp: u16,
    /// The forme's first ability (Showdown `species.abilities['0']`): a permanent forme change
    /// gives it.
    #[serde(with = "crate::snapshot::wire")]
    pub first_ability: AbilityId,
    /// The forme a battle-only forme goes back to (Showdown `battleOnly` / `changesFrom`).
    #[serde(with = "crate::snapshot::wire")]
    pub changes_from: Option<SpeciesId>,
    /// It is a mega forme (Showdown `isMega`, DESIGN.md §44.3): what a Mega Stone's or Mega
    /// Rayquaza's `canMegaEvo` looks for.
    pub mega: bool,
    /// The move this forme needs (Showdown `requiredMove`; Mega Rayquaza only).
    #[serde(with = "crate::snapshot::wire")]
    pub required_move: Option<crate::ids::MoveId>,
}

/// What Transform copied from its target (Showdown `transformInto`, DESIGN.md §41.7): read in
/// place of the Pokémon's own values while it stays on the field, and written to by whatever
/// changes them meanwhile (Soak, Skill Swap, Power Split, PP spent); leaving drops it
/// (`clearVolatile`). Boosts, critical-hit volatiles and Gen 1's modified stats are copied into
/// the Pokémon's own fields, which leaving clears anyway.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransformState {
    /// The Pokémon it transformed into.
    #[serde(with = "crate::snapshot::wire")]
    pub into: PokemonId,
    #[serde(with = "crate::snapshot::wire")]
    pub species: Option<SpeciesId>,
    /// The target's types before Roost took Flying out (`roost.typeWas`).
    pub types: PokemonTypes,
    /// The five stored stats; HP stays the Pokémon's own.
    pub stats: BattleStats,
    /// Gen 3+ the target's ability; Gen 1-2 the Pokémon's own (no abilities).
    #[serde(with = "crate::snapshot::wire")]
    pub ability: AbilityId,
    /// The target's moves with Transform's PP (`TransformRules::max_pp`).
    pub moves: MoveSlots,
    /// Gen 2-4 the target's Hidden Power; Gen 5+ the Pokémon's own.
    #[serde(with = "crate::snapshot::wire")]
    pub hidden_power: (PokemonType, u8),
}
