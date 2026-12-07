//! What a side chooses: its actions (`SideChoice`, `SlotChoice`, `ActionChoice` with a
//! `MechanicChoice`), a forced replacement's and a Revival Blessing's choice.

use crate::ids::{MoveSlot, PokemonId, PositionId, SideId};
use crate::rules::DeclaredTarget;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MechanicChoice {
    MegaEvolve,
    /// Ultra Burst (Q1: a mechanic of its own, counted apart from Mega Evolution).
    UltraBurst,
    ZMove,
    Dynamax,
    Terastallize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionChoice {
    Move {
        slot: MoveSlot,
        target: Option<DeclaredTarget>,
        mechanic: Option<MechanicChoice>,
    },
    Switch {
        pokemon: PokemonId,
    },
    Pass,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotChoice {
    pub actor: PokemonId,
    pub action: ActionChoice,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideChoice {
    pub side: SideId,
    pub actions: Vec<SlotChoice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForcedReplacement {
    pub position: PositionId,
    pub pokemon: PokemonId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForcedSwitchChoice {
    pub side: SideId,
    pub replacements: Vec<ForcedReplacement>,
}

/// The answer to `BattleRequest::Revive`: the fainted Pokémon that comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviveChoice {
    pub side: SideId,
    pub pokemon: PokemonId,
}
