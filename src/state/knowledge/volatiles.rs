//! The volatiles observers have seen on a Pokémon, and which of them they see.

use crate::ids::PokemonId;
use crate::state::conditions::{VolatileConditionKind, VolatileSet};

use super::learn::Knowledge;

/// Which volatiles the observers see start and go (DESIGN.md §47.0 item 13, R-M10-26), by
/// generation (`ConditionRules::volatile_visibility`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VolatileVisibility {
    /// Kinds whose start shows nothing: the battle's counters, marks and locks, and a
    /// generation's silent ones.
    pub unseen: VolatileSet,
    /// Kinds whose end shows nothing (no line): seen on until the Pokémon leaves the field, or
    /// acts (`until_it_acts`).
    pub ending_unseen: VolatileSet,
    /// Kinds seen gone as the Pokémon next acts (`-singlemove`, a recharge, Focus Punch's
    /// focus).
    pub until_it_acts: VolatileSet,
    /// Kinds seen gone as the turn ends (`-singleturn`).
    pub for_the_turn: VolatileSet,
}

impl Knowledge {
    /// `pokemon` leaves the field: its volatiles go with it, kept for a Baton Pass to hand on.
    pub(super) fn volatiles_leave(&mut self, pokemon: PokemonId) {
        self.left_with.retain(|(on, _)| *on != pokemon);
        let mut index = 0;
        while index < self.volatiles.len() {
            if self.volatiles[index].0 == pokemon {
                let left = self.volatiles.remove(index);
                self.left_with.push(left);
            } else {
                index += 1;
            }
        }
    }

    /// The volatiles seen on `pokemon` now, in the order they started.
    pub fn volatiles_seen(
        &self,
        pokemon: PokemonId,
    ) -> impl Iterator<Item = VolatileConditionKind> + '_ {
        self.volatiles
            .iter()
            .filter(move |(on, _)| *on == pokemon)
            .map(|(_, kind)| *kind)
    }
}
