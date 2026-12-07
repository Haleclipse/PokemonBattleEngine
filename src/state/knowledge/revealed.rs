//! What a Pokémon has shown of its ability and item (`Revealed`), an Illusion's disguise kept
//! apart until it is unmasked.

use serde::{Deserialize, Serialize};

use crate::ids::{AbilityId, ItemId, PokemonId};

use super::learn::Knowledge;

/// What observers know of a Pokémon's ability and item, by the one seen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revealed {
    /// Its ability, once named; forgotten when it changes unnamed (Skill Swap, a Transform),
    /// back to its own as it leaves the field.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) ability: Option<AbilityId>,
    /// Its own ability, the one it comes in with: named while unchanged since it came in;
    /// forgotten when a forme for good brings another (a Mega Evolution).
    #[serde(with = "crate::snapshot::wire")]
    pub(super) own_ability: Option<AbilityId>,
    /// Its ability changed since it came in.
    pub(super) ability_changed: bool,
    /// The Pokémon whose ability it took by Transform, nothing naming it since: whoever knows
    /// that one's ability knows its own (`PokemonView::ability`).
    #[serde(with = "crate::snapshot::wire")]
    pub(super) copied_from: Option<PokemonId>,
    /// Its item: `Some(Some(item))` once named, `Some(None)` once seen lost, `None` unknown.
    #[serde(with = "crate::snapshot::wire::option_option")]
    pub(super) item: Option<Option<ItemId>>,
    /// The item last seen lost.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) lost: Option<ItemId>,
}

impl Revealed {
    /// Its ability, as last named (`None`: unknown).
    pub fn ability(&self) -> Option<AbilityId> {
        self.ability
    }

    /// The Pokémon whose ability it took by Transform (`Revealed::copied_from`).
    pub fn copied_from(&self) -> Option<PokemonId> {
        self.copied_from
    }

    /// Its item: `Some(Some(item))` named, `Some(None)` seen lost, `None` unknown.
    pub fn item(&self) -> Option<Option<ItemId>> {
        self.item
    }
}

/// What an Illusion's holder shows while it stands in its disguise (DESIGN.md §47.0 item 11):
/// the disguise's record as the observers believe it, and which of it the holder set. Unmasked,
/// what the holder set is its own; gone still disguised, it is what they believe of the disguise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Worn {
    #[serde(with = "crate::snapshot::wire")]
    pub(super) holder: PokemonId,
    #[serde(with = "crate::snapshot::wire")]
    pub(super) disguise: PokemonId,
    pub(super) revealed: Revealed,
    pub(super) ability_set: bool,
    pub(super) item_set: bool,
}

/// The part of a record a disclosure sets.
#[derive(Clone, Copy)]
pub(super) enum Part {
    Ability,
    Item,
}

impl Knowledge {
    /// `pokemon` (the one seen) comes in or leaves: its ability is its own again.
    pub(super) fn ability_back(&mut self, pokemon: PokemonId) {
        if let Some((_, seen)) = self.revealed.iter_mut().find(|(id, _)| *id == pokemon) {
            seen.ability = seen.own_ability;
            seen.ability_changed = false;
            seen.copied_from = None;
        }
    }

    /// The holder `pokemon`, unmasked where it stands: what it showed in its disguise is its own;
    /// the disguise is as it was believed before.
    pub(super) fn unmask(&mut self, pokemon: PokemonId) {
        let Some(index) = self.worn.iter().position(|worn| worn.holder == pokemon) else {
            return;
        };
        let worn = self.worn.remove(index);
        let own = self.own_record(pokemon);
        if worn.ability_set {
            own.ability = worn.revealed.ability;
            own.ability_changed = worn.revealed.ability_changed;
            if !worn.revealed.ability_changed {
                own.own_ability = worn.revealed.ability;
            }
        }
        if worn.item_set {
            own.item = worn.revealed.item;
            own.lost = worn.revealed.lost;
        }
    }

    /// The holder `pokemon` leaves the field (or faints) still disguised: what it showed is what
    /// the observers believe of the disguise.
    pub(super) fn leave_disguised(&mut self, pokemon: PokemonId) {
        let Some(index) = self.worn.iter().position(|worn| worn.holder == pokemon) else {
            return;
        };
        let worn = self.worn.remove(index);
        *self.own_record(worn.disguise) = worn.revealed;
    }

    /// The record of `pokemon` itself.
    pub(super) fn own_record(&mut self, pokemon: PokemonId) -> &mut Revealed {
        let index = match self.revealed.iter().position(|(id, _)| *id == pokemon) {
            Some(index) => index,
            None => {
                self.revealed.push((pokemon, Revealed::default()));
                self.revealed.len() - 1
            }
        };
        &mut self.revealed[index].1
    }

    /// The record of what `pokemon` — as it is seen — has shown, `part` of it to be set: a
    /// holder in its disguise sets the disguise's as the observers believe it (`Worn`).
    pub(super) fn revealed_mut(&mut self, pokemon: PokemonId, part: Part) -> &mut Revealed {
        let seen = self.seen_as(pokemon).unwrap_or(pokemon);
        if seen != pokemon {
            let index = match self.worn.iter().position(|worn| worn.holder == pokemon) {
                Some(index) => index,
                None => {
                    let revealed = self.revealed(seen);
                    self.worn.push(Worn {
                        holder: pokemon,
                        disguise: seen,
                        revealed,
                        ability_set: false,
                        item_set: false,
                    });
                    self.worn.len() - 1
                }
            };
            let worn = &mut self.worn[index];
            match part {
                Part::Ability => worn.ability_set = true,
                Part::Item => worn.item_set = true,
            }
            return &mut worn.revealed;
        }
        let index = match self.revealed.iter().position(|(id, _)| *id == seen) {
            Some(index) => index,
            None => {
                self.revealed.push((seen, Revealed::default()));
                self.revealed.len() - 1
            }
        };
        &mut self.revealed[index].1
    }

    /// What `pokemon` (the one seen) has shown of its ability and item: while a holder stands
    /// disguised as it and has shown something, what the observers believe of it then.
    pub fn revealed(&self, pokemon: PokemonId) -> Revealed {
        if let Some(worn) = self.worn.iter().find(|worn| worn.disguise == pokemon) {
            return worn.revealed;
        }
        self.revealed
            .iter()
            .find(|(id, _)| *id == pokemon)
            .map(|(_, revealed)| *revealed)
            .unwrap_or_default()
    }
}
