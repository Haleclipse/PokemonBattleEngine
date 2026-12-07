//! Where observers have seen a Pokémon: on the field, fainting, as it last left (`Sighting`).

use serde::{Deserialize, Serialize};

use crate::dex::PokemonType;
use crate::ids::{PokemonId, SpeciesId};
use crate::state::pokemon::NonVolatileStatus;

use super::learn::Knowledge;

/// What observers last saw of a Pokémon, as it left the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sighting {
    pub hp: u16,
    pub max_hp: u16,
    #[serde(with = "crate::snapshot::wire")]
    pub status: Option<NonVolatileStatus>,
    /// The species it showed (an Illusion's disguise's).
    #[serde(with = "crate::snapshot::wire")]
    pub species: Option<SpeciesId>,
    /// The level it showed: its own, through an Illusion too.
    pub level: u8,
    /// The type it showed Terastallized into: its own, through an Illusion too (a disguise that
    /// left Terastallized is believed so).
    #[serde(with = "crate::snapshot::wire")]
    pub terastallized: Option<PokemonType>,
}

impl Knowledge {
    pub(super) fn is_on_field(&self, pokemon: PokemonId) -> bool {
        self.on_field.iter().any(|(on, _)| *on == pokemon)
    }

    /// Whether `pokemon` was seen fainting (and not seen since).
    pub fn seen_fainted(&self, pokemon: PokemonId) -> bool {
        self.fainted.contains(&pokemon)
    }

    /// The Pokémon observers see `pokemon` as, while it is on the field.
    pub fn seen_as(&self, pokemon: PokemonId) -> Option<PokemonId> {
        self.on_field
            .iter()
            .find(|(on, _)| *on == pokemon)
            .map(|(_, seen)| *seen)
    }

    pub(super) fn sighting_mut(&mut self, pokemon: PokemonId) -> Option<&mut Sighting> {
        self.sightings
            .iter_mut()
            .find(|(seen, _)| *seen == pokemon)
            .map(|(_, sighting)| sighting)
    }

    /// Whether `pokemon` has been seen on the field.
    pub fn has_appeared(&self, pokemon: PokemonId) -> bool {
        self.appeared.contains(&pokemon)
    }

    /// What was last seen of `pokemon` as it left the field, if it has.
    pub fn sighting(&self, pokemon: PokemonId) -> Option<Sighting> {
        self.sightings
            .iter()
            .find(|(seen, _)| *seen == pokemon)
            .map(|(_, sighting)| *sighting)
    }
}
