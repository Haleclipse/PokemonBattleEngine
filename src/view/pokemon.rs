//! `PokemonView`: a Pokémon as an observer sees it — its HP as the format shares it, the
//! moves and the volatiles the battle has shown.

use std::borrow::Cow;

use crate::dex::PokemonType;
use crate::ids::{AbilityId, ItemId, MoveId, PokemonId, SideId, SpeciesId};
use crate::state::{
    Gender, Knowledge, MoveSlotState, NonVolatileStatus, PokemonState, Sighting, Stat,
    VolatileConditionKind,
};

use super::battle::BattleView;
use super::observer::Seen;

/// A Pokémon's HP as an observer sees it: exactly, or as Showdown shares it with the other
/// side (`getHealth`): a percentage rounded up (99 while not full), or 48ths of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum Hp {
    Exact { hp: u16, max: u16 },
    Percent(u8),
    Pixels(u8),
}

/// A move an observer knows a Pokémon has (DESIGN.md §47.0 item 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevealedMove {
    pub(super) move_id: MoveId,
    pub(super) pp: Seen<(u8, u8)>,
    pub(super) observed_uses: u16,
}

impl RevealedMove {
    pub fn move_id(&self) -> MoveId {
        self.move_id
    }

    /// Its PP and maximum PP: known to an observer that knows its side alone.
    pub fn pp(&self) -> Seen<(u8, u8)> {
        self.pp
    }

    /// The times everyone saw the Pokémon use it by its own action: a two-turn move or a lock
    /// once, as it starts; not a call, a dance, a reflection. Not the PP it paid: Pressure's, a
    /// Spite's are the observer's to reckon.
    pub fn observed_uses(&self) -> u16 {
        self.observed_uses
    }
}

/// What an observer knows of a Pokémon's moves (DESIGN.md §47.0 item 13): to one that knows its
/// side, its slots; else the moves it was seen to have, never its slots or their order.
#[derive(Clone)]
pub struct MovesView<'a> {
    pub(super) pokemon: PokemonView<'a>,
    pub(super) knowledge: Cow<'a, Knowledge>,
}

impl MovesView<'_> {
    /// The moves the observer knows the Pokémon has now: its slots, in order, to an observer
    /// that knows its side, or that knows the side of the Pokémon it transformed into (it took
    /// them all); else the ones seen, in the order first seen — Mimic's copy in Mimic's place,
    /// a Pokémon transformed into another the moves known of that one.
    pub fn revealed(&self) -> impl Iterator<Item = RevealedMove> + '_ {
        let id = self.pokemon.pokemon.id();
        let knowledge = &*self.knowledge;
        let slots = self.slots();
        let pp_known = self.pokemon.known();
        let uses = slots.map(|slots| knowledge.observed_slot_uses(id, slots));
        let from_slots = slots
            .into_iter()
            .flatten()
            .zip(uses.into_iter().flatten())
            .map(move |(slot, observed_uses)| RevealedMove {
                move_id: slot.move_id,
                pp: if pp_known {
                    Seen::Known((slot.pp, slot.max_pp))
                } else {
                    Seen::Unknown
                },
                observed_uses,
            });
        let sees = self.sees();
        let seen = slots
            .is_none()
            .then(|| knowledge.moves_seen(id, self.pokemon.id(), sees))
            .into_iter()
            .flatten()
            .map(|(move_id, observed_uses)| RevealedMove {
                move_id,
                pp: Seen::Unknown,
                observed_uses,
            });
        from_slots.chain(seen)
    }

    /// Whether the observer knows these are all its moves: when it knows its slots, saw them all
    /// in the requests of one of its own that took them by Transform or on an open team sheet,
    /// or four different ones were seen (a Pokémon has four at most).
    pub fn complete(&self) -> bool {
        let pokemon = self.pokemon.pokemon.id();
        let owner = self
            .knowledge
            .transformed_into(pokemon)
            .unwrap_or(self.pokemon.id());
        self.slots().is_some()
            || self.knowledge.moves_copied_by(owner, self.sees())
            || self.knowledge.sheet_shown(owner)
            || self.revealed().count() >= 4
    }

    /// Whether the observer is on the side of `pokemon` (one that took moves by Transform).
    fn sees(&self) -> impl Fn(PokemonId) -> bool + Copy + '_ {
        let view = self.pokemon.view;
        move |pokemon| {
            view.engine
                .state()
                .pokemon(pokemon)
                .is_some_and(|pokemon| view.eye.knows(pokemon.side))
        }
    }

    /// The Pokémon's slots, when the observer knows them.
    fn slots(&self) -> Option<&[MoveSlotState]> {
        let pokemon = self.pokemon.pokemon;
        if self.pokemon.known() {
            return Some(pokemon.move_slots());
        }
        let into = self.knowledge.transformed_into(pokemon.id())?;
        let side = self.pokemon.view.engine.state().pokemon(into)?.side;
        self.pokemon
            .view
            .eye
            .knows(side)
            .then(|| pokemon.move_slots())
    }
}

/// A Pokémon as the view's observer sees it: through an Illusion that fools them.
#[derive(Clone, Copy)]
pub struct PokemonView<'a> {
    pub(super) view: BattleView<'a>,
    /// The Pokémon itself.
    pub(super) pokemon: &'a PokemonState,
    /// What it appears to be: itself, or the disguise an Illusion shows this observer.
    pub(super) shown: &'a PokemonState,
    /// Off the field, to an observer that does not know its side: how it was last seen.
    pub(super) sighting: Option<Sighting>,
    /// Off the field to the observer, which does not know its side (it may stand there under
    /// an Illusion that shows another): no stages.
    pub(super) off_field: bool,
    /// Off the field and seen fainting by the observer, which does not know its side: itself, or
    /// an Illusion's holder in its guise.
    pub(super) seen_fainted: bool,
}

impl<'a> PokemonView<'a> {
    /// Whether the observer knows everything of this Pokémon.
    fn known(&self) -> bool {
        self.view.eye.knows(self.pokemon.side)
    }

    /// Its id as it appears: the disguise's while an Illusion fools the observer.
    pub fn id(&self) -> PokemonId {
        self.shown.id()
    }

    pub fn side(&self) -> SideId {
        self.pokemon.side
    }

    /// Its species as it appears (a forme it changed into included). To an observer that does
    /// not know its side, a forme that shows its base species (`dex::HIDDEN_FORMES`: Rockruff
    /// with Own Tempo) is that base species.
    pub fn species(&self) -> Option<SpeciesId> {
        let species = match self.sighting {
            Some(sighting) => sighting.species?,
            None => crate::engine::species_of(self.shown)?,
        };
        if self.known() {
            return Some(species);
        }
        let dex = self.view.engine.dex();
        Some(
            dex.species_by_id(species)
                .map_or(species, |resolved| dex.shown_species(resolved).id),
        )
    }

    /// Its level: its own, through an Illusion too. Showdown's details show the disguise's
    /// species and gender with the wearer's level (`getFullDetails`); the Illusion Level Mod,
    /// which shows the disguise's, belongs to Showdown's random battles alone.
    pub fn level(&self) -> u8 {
        self.sighting
            .or_else(|| self.fell())
            .map_or(self.pokemon.level, |sighting| sighting.level)
    }

    pub fn gender(&self) -> Gender {
        self.shown.gender
    }

    /// Its HP: exactly for an observer that knows its side, else as the format shares it
    /// (`HpReport`).
    pub fn hp(&self) -> Hp {
        let (hp, max) = (self.pokemon.hp, self.pokemon.max_hp);
        if self.known() {
            return Hp::Exact { hp, max };
        }
        // Off the field, as it was last seen; a faint is seen, out of the max HP it fell with
        // (a forme going back as it faints takes its own, unseen).
        let (hp, max) = match self.sighting {
            _ if self.seen_fainted => (0, self.fell().map_or(max, |fell| fell.max_hp)),
            Some(sighting) => (sighting.hp, sighting.max_hp),
            _ => (hp, max),
        };
        shared_hp(self.view.engine.rules().hp_report, hp, max)
    }

    /// Whether it fainted: off the field, to an observer that does not know its side, whether
    /// it was seen fainting — an Illusion's holder fainted in another's guise.
    pub fn fainted(&self) -> bool {
        if self.off_field {
            self.seen_fainted
        } else {
            self.pokemon.is_fainted()
        }
    }

    /// Its status: none once it fainted (Showdown's `fnt`), whatever the battle ended before
    /// clearing.
    pub fn status(&self) -> Option<NonVolatileStatus> {
        if self.fainted() {
            return None;
        }
        match self.sighting {
            // A disguise was seen fainting in its guise: nothing of it was seen.
            _ if self.seen_fainted && !self.pokemon.is_fainted() => None,
            Some(sighting) => sighting.status,
            _ => self.pokemon.status.as_ref().map(|status| status.kind),
        }
    }

    /// How the observer saw it fall, where it saw it fall as itself.
    fn fell(&self) -> Option<Sighting> {
        if !self.seen_fainted {
            return None;
        }
        self.view.engine.knowledge().sighting(self.pokemon.id())
    }

    /// Its stage in `stat`: public.
    pub fn boost(&self, stat: Stat) -> i8 {
        if self.off_field {
            return 0;
        }
        self.pokemon.stages.get(stat)
    }

    /// The type it has Terastallized into: public — off the field, as it was last seen (a
    /// disguise an Illusion's holder Terastallized in, and left in, is believed Terastallized);
    /// seen fainting, as it fell — the faint ends it with no line (Showdown's details keep it,
    /// as a Revival Blessing finds it, R-M11-82).
    pub fn terastallized(&self) -> Option<PokemonType> {
        if let Some(fell) = self.fell() {
            return fell.terastallized;
        }
        self.sighting
            .map_or(self.pokemon.terastallized, |sighting| {
                sighting.terastallized
            })
    }

    /// Its item: to an observer that does not know its side, the one last seen named or at work
    /// (`KnownNone` once seen lost), until then `Unknown`.
    pub fn item(&self) -> Seen<ItemId> {
        if self.known() {
            return Seen::known(self.pokemon.held_item);
        }
        match self.view.engine.knowledge().revealed(self.id()).item() {
            Some(item) => Seen::known(item),
            None => Seen::Unknown,
        }
    }

    /// Its ability: to an observer that does not know its side, the one last seen named, until
    /// then — or once it changed unnamed — `Unknown`; but one it took by Transform from a
    /// Pokémon of the observer's own side, which the observer knows.
    pub fn ability(&self) -> Seen<AbilityId> {
        if self.known() {
            return Seen::Known(self.pokemon.battle_ability());
        }
        let revealed = self.view.engine.knowledge().revealed(self.id());
        match revealed.ability() {
            Some(ability) => Seen::Known(ability),
            None if revealed.copied_from().is_some_and(|from| {
                self.view
                    .engine
                    .state()
                    .pokemon(from)
                    .is_some_and(|from| self.view.eye.knows(from.side))
            }) =>
            {
                Seen::Known(self.pokemon.battle_ability())
            }
            None => Seen::Unknown,
        }
    }

    /// Its moves, as the observer knows them (`MovesView`).
    pub fn moves(&self) -> MovesView<'a> {
        MovesView {
            pokemon: *self,
            knowledge: self.view.engine.knowledge(),
        }
    }

    /// Its volatile conditions (confusion, Substitute, Taunt …), as the observer knows them
    /// (`VolatilesView`).
    pub fn volatiles(&self) -> VolatilesView<'a> {
        VolatilesView {
            pokemon: *self,
            knowledge: self.view.engine.knowledge(),
        }
    }
}

/// What an observer knows of a Pokémon's volatile conditions (DESIGN.md §47.0 item 13): to one
/// that knows its side, all of them; else those that showed themselves as they started and are
/// still on, as far as it saw — none of the battle's own counters and marks, and an empty list
/// says only that none is known.
#[derive(Clone)]
pub struct VolatilesView<'a> {
    pub(super) pokemon: PokemonView<'a>,
    pub(super) knowledge: Cow<'a, Knowledge>,
}

impl VolatilesView<'_> {
    pub fn iter(&self) -> impl Iterator<Item = VolatileConditionKind> + '_ {
        let pokemon = &self.pokemon;
        let known = pokemon.known();
        let own = known
            .then(|| pokemon.pokemon.volatiles.entries().iter())
            .into_iter()
            .flatten()
            .map(|volatile| volatile.kind());
        // Off the field, to an observer that does not know its side: none.
        let seen = (!known && !pokemon.off_field)
            .then(|| self.knowledge.volatiles_seen(pokemon.pokemon.id()))
            .into_iter()
            .flatten();
        own.chain(seen)
    }

    pub fn contains(&self, kind: VolatileConditionKind) -> bool {
        self.iter().any(|seen| seen == kind)
    }
}

/// HP as the format shares it with the other side and spectators (`HpReport`).
pub(crate) fn shared_hp(report: crate::rules::HpReport, hp: u16, max: u16) -> Hp {
    match report {
        crate::rules::HpReport::Exact => Hp::Exact { hp, max },
        crate::rules::HpReport::Percentage => Hp::Percent(shared_percent(hp, max)),
        crate::rules::HpReport::Pixels => Hp::Pixels(shared_pixels(hp, max)),
    }
}

/// Showdown `getHealth`'s shared HP in 48ths: the ratio's 48ths rounded down, 1 at the least
/// while the Pokémon stands, 0 once it fainted.
fn shared_pixels(hp: u16, max: u16) -> u8 {
    if hp == 0 || max == 0 {
        return 0;
    }
    ((u32::from(hp) * 48 / u32::from(max)).max(1)) as u8
}

/// Showdown `getHealth`'s shared HP with percentages (`HpReport::Percentage`): the ratio as a
/// percentage rounded up, 99 while the Pokémon is not full, 0 once it fainted.
fn shared_percent(hp: u16, max: u16) -> u8 {
    if hp == 0 || max == 0 {
        return 0;
    }
    let percent = (u32::from(hp) * 100).div_ceil(u32::from(max)).min(100);
    if percent == 100 && hp < max {
        99
    } else {
        percent as u8
    }
}
