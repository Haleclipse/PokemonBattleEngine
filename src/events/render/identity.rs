//! A Pokémon as an observer sees it: under the identity it shows, where it stands, its details,
//! species and HP.

use crate::events::battle_event::{Details, PokemonAt};
use crate::ids::{PokemonId, PositionId, SideId, SpeciesId};
use crate::state::{Gender, Sighting};
use crate::view::{Eye, Hp};
use crate::{engine, view};

use super::renderer::Renderer;

impl Renderer<'_> {
    /// `pokemon`'s HP as `eye` sees it: exactly where it knows the side, else as the format
    /// shares it.
    pub(super) fn hp(&self, eye: Eye, pokemon: PokemonId, hp: u16, max: u16) -> Hp {
        if self.knows(eye, pokemon) {
            return Hp::Exact { hp, max };
        }
        view::shared_hp(self.rules.hp_report, hp, max)
    }

    /// The Pokémon `eye` sees coming in: `pokemon` itself where it knows the side, else
    /// `seen_as`, the disguise its Illusion shows.
    pub(super) fn shown_as(&self, eye: Eye, pokemon: PokemonId, seen_as: PokemonId) -> PokemonId {
        if self.knows(eye, pokemon) {
            pokemon
        } else {
            seen_as
        }
    }

    /// `pokemon`'s details as `eye` sees it come into view (`sighting`), as `seen_as`: the
    /// disguise's species and gender, its own level, HP, status and Tera.
    pub(super) fn details(
        &self,
        eye: Eye,
        pokemon: PokemonId,
        seen_as: PokemonId,
        sighting: &Sighting,
    ) -> Details {
        let shown = self.shown_as(eye, pokemon, seen_as);
        let species = if shown == pokemon {
            sighting.species
        } else {
            self.state.pokemon(shown).and_then(engine::species_of)
        };
        Details {
            species: species.map(|species| self.species(eye, pokemon, species)),
            level: sighting.level,
            gender: self
                .state
                .pokemon(shown)
                .map_or(Gender::Genderless, |shown| shown.gender),
            hp: self.hp(eye, pokemon, sighting.hp, sighting.max_hp),
            status: sighting.status,
            terastallized: sighting.terastallized,
        }
    }

    /// `pokemon`'s side (P1's for one not in the battle, which no event names).
    pub(super) fn side(&self, pokemon: PokemonId) -> SideId {
        self.state
            .pokemon(pokemon)
            .map_or(SideId::P1, |holder| holder.side)
    }

    /// Whether `eye` knows `pokemon`'s side in full.
    pub(super) fn knows(&self, eye: Eye, pokemon: PokemonId) -> bool {
        self.state
            .pokemon(pokemon)
            .is_some_and(|holder| eye.knows(holder.side))
    }

    /// `pokemon` as `eye` sees it, and where it stands.
    pub(super) fn id(&self, eye: Eye, pokemon: PokemonId) -> PokemonAt {
        PokemonAt {
            pokemon: self.shown_id(eye, pokemon),
            at: self.at(pokemon),
        }
    }

    /// `pokemon`'s id as `eye` sees it: an Illusion's disguise, where the eye does not know its
    /// side.
    pub(super) fn shown_id(&self, eye: Eye, pokemon: PokemonId) -> PokemonId {
        if self.knows(eye, pokemon) {
            return pokemon;
        }
        self.state.knowledge.seen_as(pokemon).unwrap_or(pokemon)
    }

    /// Where `pokemon` stands as the event happens; none off the field.
    pub(super) fn at(&self, pokemon: PokemonId) -> Option<PositionId> {
        self.positions
            .iter()
            .find(|(standing, _)| *standing == pokemon)
            .map(|(_, position)| *position)
    }

    /// `species` as `eye` sees `pokemon` take it: a forme its details hide as its base species,
    /// where the eye does not know its side (`PokemonView::species`).
    pub(super) fn species(&self, eye: Eye, pokemon: PokemonId, species: SpeciesId) -> SpeciesId {
        if self.knows(eye, pokemon) {
            return species;
        }
        self.dex
            .species_by_id(species)
            .map_or(species, |resolved| self.dex.shown_species(resolved).id)
    }
}
