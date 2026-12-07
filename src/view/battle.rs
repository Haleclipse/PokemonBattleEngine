//! `BattleView`: the battle as an observer sees it, and `BattleEngine`'s two ways in.

use crate::engine::BattleEngine;
use crate::ids::SideId;
use crate::spec::Generation;
use crate::state::{BattlePhase, PokemonState};

use super::field::FieldView;
use super::observer::{Eye, Observer};
use super::pokemon::PokemonView;
use super::side::SideView;

/// A battle as one observer sees it.
#[derive(Clone, Copy)]
pub struct BattleView<'a> {
    pub(super) engine: &'a BattleEngine,
    pub(super) eye: Eye,
}

impl<'a> BattleView<'a> {
    pub(crate) fn observed(engine: &'a BattleEngine, observer: Observer) -> Self {
        Self {
            engine,
            eye: Eye::Observer(observer),
        }
    }

    pub(crate) fn omniscient(engine: &'a BattleEngine) -> Self {
        Self {
            engine,
            eye: Eye::Omniscient,
        }
    }

    /// The observer, `None` for the omniscient view.
    pub fn observer(&self) -> Option<Observer> {
        match self.eye {
            Eye::Observer(observer) => Some(observer),
            Eye::Omniscient => None,
        }
    }

    pub fn turn(&self) -> u32 {
        self.engine.state().turn
    }

    pub fn phase(&self) -> BattlePhase {
        self.engine.state().phase
    }

    pub fn generation(&self) -> Generation {
        self.engine.rules().generation
    }

    pub fn side(&self, side: SideId) -> SideView<'a> {
        SideView { view: *self, side }
    }

    pub fn field(&self) -> FieldView<'a> {
        FieldView { view: *self }
    }

    /// `pokemon` as this view shows it, through the Illusion it may wear.
    pub(super) fn pokemon(&self, pokemon: &'a PokemonState) -> PokemonView<'a> {
        let state = self.engine.state();
        // An Illusion fools every eye but its own side's and the omniscient one.
        let shown = pokemon
            .illusion
            .filter(|_| !self.eye.knows(pokemon.side))
            .and_then(|disguise| state.pokemon(disguise))
            .unwrap_or(pokemon);
        PokemonView {
            view: *self,
            pokemon,
            shown,
            sighting: None,
            off_field: false,
            seen_fainted: false,
        }
    }

    /// A member of a side the view does not know, as it sees it: the one standing on the field
    /// as it (itself, or a holder disguised as it), or the member as it last saw it.
    #[inline(never)]
    pub(super) fn seen_member(&self, member: &'a PokemonState) -> PokemonView<'a> {
        let state = self.engine.state();
        let standing = state
            .side(member.side)
            .active
            .iter()
            .flatten()
            .filter_map(|id| state.pokemon(*id))
            .find(|standing| self.pokemon(standing).id() == member.id());
        match standing {
            Some(standing) => self.pokemon(standing),
            None => self.remembered(member),
        }
    }

    /// `pokemon`, off the field, as this view last saw it (`Sighting`): an observer that does
    /// not know its side knows it as it was when it left.
    fn remembered(&self, pokemon: &'a PokemonState) -> PokemonView<'a> {
        let known = self.eye.knows(pokemon.side);
        let knowledge = self.engine.knowledge();
        // Seen fainting, on the field: what was seen of it before is past. One that fainted
        // unseen — an Illusion's holder, in another's guise — is as it was last seen.
        let seen_fainted = !known && knowledge.seen_fainted(pokemon.id());
        let sighting = (!known && !seen_fainted)
            .then(|| knowledge.sighting(pokemon.id()))
            .flatten();
        PokemonView {
            view: *self,
            pokemon,
            shown: pokemon,
            sighting,
            off_field: !known,
            seen_fainted,
        }
    }
}

impl BattleEngine {
    /// The battle as `observer` sees it (DESIGN.md §47.0 item 8): borrowed, never copied.
    pub fn view(&self, observer: Observer) -> BattleView<'_> {
        BattleView::observed(self, observer)
    }

    /// The battle as it is, every hidden thing included (DESIGN.md §47.0 item 9): for trusted
    /// hosts, research and AI alone — never a client's.
    pub fn omniscient_view(&self) -> BattleView<'_> {
        BattleView::omniscient(self)
    }
}
