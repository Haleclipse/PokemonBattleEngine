//! `EffectSource`: what an effect comes from.

use crate::ids::{AbilityId, ItemId, MoveId, PokemonId};
use crate::state::{
    NonVolatileStatus, SideConditionKind, TerrainKind, VolatileConditionKind, WeatherKind,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectSource {
    Ability {
        pokemon: PokemonId,
        ability: AbilityId,
    },
    Item {
        pokemon: PokemonId,
        item: ItemId,
    },
    Move {
        pokemon: PokemonId,
        move_id: MoveId,
    },
    Status(NonVolatileStatus),
    Volatile(VolatileConditionKind),
    SideCondition(SideConditionKind),
    Weather(WeatherKind),
    Terrain(TerrainKind),
    Rule,
}

impl EffectSource {
    /// The Pokémon the effect belongs to, when there is one.
    pub fn pokemon(self) -> Option<PokemonId> {
        match self {
            Self::Ability { pokemon, .. }
            | Self::Item { pokemon, .. }
            | Self::Move { pokemon, .. } => Some(pokemon),
            _ => None,
        }
    }
}
