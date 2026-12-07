//! `PreviewedView`: a member a team preview (or an open team sheet) showed.

use crate::dex::PokemonType;
use crate::ids::{AbilityId, ItemId, MoveId, SpeciesId};
use crate::state::{Gender, MemberSheet};

use super::observer::Seen;

/// A member a team preview showed (DESIGN.md §47.0 item 14), as the view's observer knows it:
/// to one that knows its side, all of it; else what the preview showed — its species (a forme
/// hidden as `Urshifu-*` as its base species), level and gender, whether it holds an item where
/// the generation's preview marks it, its Tera type under Tera Type Preview, and under open team
/// sheets its exact species, item, ability, moves and Tera type.
#[derive(Clone, Copy)]
pub struct PreviewedView<'a> {
    pub(super) sheet: &'a MemberSheet,
}

impl<'a> PreviewedView<'a> {
    /// Its species as the observer knows it: the base species while its forme is hidden
    /// (`forme_hidden`).
    pub fn species(&self) -> SpeciesId {
        self.sheet.species
    }

    /// Whether the preview hid its forme (`Urshifu-*`): `species` is then its base species, the
    /// forme any of the species'.
    pub fn forme_hidden(&self) -> bool {
        self.sheet.forme_hidden
    }

    pub fn level(&self) -> u8 {
        self.sheet.level
    }

    pub fn gender(&self) -> Gender {
        self.sheet.gender
    }

    /// Its item: an open team sheet's; `KnownNone` where a Gen 4-7 preview marked it holding
    /// none; else `Unknown`.
    pub fn item(&self) -> Seen<ItemId> {
        match self.sheet.item {
            Some(item) => Seen::known(item),
            None => Seen::Unknown,
        }
    }

    /// Its ability: an open team sheet's, else `Unknown` (a sheet's, not a battling Pokémon's:
    /// no engine entry to read it through).
    pub fn ability(&self) -> Seen<AbilityId> {
        let MemberSheet { ability, .. } = self.sheet;
        match ability {
            Some(ability) => Seen::Known(*ability),
            None => Seen::Unknown,
        }
    }

    /// All its moves, in order, when an open team sheet showed them.
    pub fn moves(&self) -> Option<&'a [MoveId]> {
        self.sheet.moves.as_deref()
    }

    /// Its Tera type: shown by Tera Type Preview or an open team sheet; `KnownNone` before Gen 9;
    /// else `Unknown`.
    pub fn tera_type(&self) -> Seen<PokemonType> {
        match self.sheet.tera_type {
            Some(tera_type) => Seen::known(tera_type),
            None => Seen::Unknown,
        }
    }
}
