//! A member as the fold knows it, and the beliefs an open team sheet gives of it.

use pokemon_battle_engine::dex::PokemonType;
use pokemon_battle_engine::events::{Details, Lasts};
use pokemon_battle_engine::ids::{AbilityId, ItemId, MoveId, PokemonId, SideId, SpeciesId};
use pokemon_battle_engine::state::{Gender, NonVolatileStatus, Stat, VolatileConditionKind};
use pokemon_battle_engine::view::Hp;

pub(super) const STATS: [Stat; 7] = [
    Stat::Attack,
    Stat::Defense,
    Stat::SpecialAttack,
    Stat::SpecialDefense,
    Stat::Speed,
    Stat::Accuracy,
    Stat::Evasion,
];

/// A Pokémon as the observer folded it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Member {
    pub(super) id: PokemonId,
    pub(super) side: SideId,
    pub(super) species: Option<SpeciesId>,
    /// The species it shows off the field: the one it came in as, or took for good.
    pub(super) own_species: Option<SpeciesId>,
    pub(super) level: u8,
    pub(super) gender: Gender,
    pub(super) hp: Hp,
    pub(super) fainted: bool,
    pub(super) status: Option<NonVolatileStatus>,
    /// Its stat stages: on the field, and as it left (what Baton Pass hands on).
    pub(super) stages: [i8; 7],
    pub(super) terastallized: Option<PokemonType>,
    pub(super) beliefs: Beliefs,
    /// The volatiles seen on it, each with how long it is seen to last.
    pub(super) volatiles: Vec<(VolatileConditionKind, Lasts)>,
    /// The ones it left the field with: what Baton Pass hands on.
    pub(super) left_with: Vec<(VolatileConditionKind, Lasts)>,
    /// This stay on the field: the moves it shows during it are its id's when it leaves, its
    /// holder's when an Illusion it was drops.
    pub(super) stay: u32,
    /// Transformed into the one seen as this id, with the uses seen of the moves it took.
    pub(super) transformed: Option<(PokemonId, Vec<(MoveId, u16)>)>,
    /// Transformed into one of the observer's own side: the moves it took, all of them in their
    /// order (the event names them).
    pub(super) took: Option<Vec<MoveId>>,
    /// The move Mimic put in Mimic's place, with its uses.
    pub(super) mimicked: Option<(MoveId, u16)>,
    /// Its move slots with their PP, to the side that knows it (its latest `MemberState`).
    pub(super) slots: Option<Vec<(MoveId, u8, u8)>>,
}

/// A move seen of the Pokémon seen as `shown`, during `stay` while it lasts.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct MoveRecord {
    pub(super) shown: PokemonId,
    pub(super) stay: Option<u32>,
    pub(super) move_id: MoveId,
    pub(super) uses: u16,
}

/// What the observer believes of a Pokémon's ability and item, by the one seen (`Knowledge`'s
/// `Revealed`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Beliefs {
    /// Its item: none unknown; `Some(None)` seen lost.
    pub(super) item: Option<Option<ItemId>>,
    /// The item last seen lost: at work after, it shows nothing new.
    pub(super) lost: Option<ItemId>,
    pub(super) shown_ability: Option<AbilityId>,
    /// Its own: the one it came in with, while unchanged since.
    pub(super) own_ability: Option<AbilityId>,
    pub(super) ability_changed: bool,
    /// The parts shown since it came in: an Illusion's holder unmasked takes them back.
    pub(super) ability_set: bool,
    pub(super) item_set: bool,
}

impl Beliefs {
    /// Coming in or leaving: its ability is its own again; nothing shown since.
    fn back(self) -> Self {
        Self {
            shown_ability: self.own_ability,
            ability_changed: false,
            ability_set: false,
            item_set: false,
            ..self
        }
    }

    pub(super) fn ability_shown(&mut self, ability: AbilityId) {
        self.shown_ability = Some(ability);
        if !self.ability_changed {
            self.own_ability = Some(ability);
        }
        self.ability_set = true;
    }

    pub(super) fn own_ability_shown(&mut self, ability: AbilityId) {
        self.shown_ability = Some(ability);
        self.own_ability = Some(ability);
        self.ability_changed = false;
        self.ability_set = true;
    }

    pub(super) fn ability_replaced(&mut self, old: Option<AbilityId>, new: Option<AbilityId>) {
        if !self.ability_changed && old.is_some() {
            self.own_ability = old;
        }
        self.shown_ability = new;
        self.ability_changed = true;
        self.ability_set = true;
    }

    pub(super) fn item_shown(&mut self, item: ItemId) {
        self.item = Some(Some(item));
        self.item_set = true;
    }

    pub(super) fn item_acted(&mut self, item: ItemId) {
        if self.lost != Some(item) {
            self.item = Some(Some(item));
        }
        self.item_set = true;
    }

    pub(super) fn item_lost(&mut self, item: ItemId) {
        self.item = Some(None);
        self.lost = Some(item);
        self.item_set = true;
    }
}

impl Member {
    pub(super) fn new(id: PokemonId, side: SideId, details: &Details, beliefs: Beliefs) -> Self {
        Self {
            id,
            side,
            species: details.species,
            own_species: details.species,
            level: details.level,
            gender: details.gender,
            hp: details.hp,
            fainted: false,
            status: details.status,
            stages: [0; 7],
            terastallized: details.terastallized,
            beliefs: beliefs.back(),
            volatiles: Vec::new(),
            left_with: Vec::new(),
            stay: 0,
            transformed: None,
            took: None,
            mimicked: None,
            slots: None,
        }
    }

    /// As it leaves the field: its own species, its own ability; its volatiles go with it.
    pub(super) fn leave(&mut self) {
        self.species = self.own_species;
        self.beliefs = self.beliefs.back();
        self.left_with = std::mem::take(&mut self.volatiles);
    }

    /// It acts (a move, a `cant`): the volatiles seen to last until then end.
    pub(super) fn act(&mut self) {
        self.volatiles
            .retain(|(_, lasts)| *lasts != Lasts::UntilItActs);
    }
}

pub(super) fn key(kind: impl std::fmt::Debug) -> String {
    format!("{kind:?}")
}

/// HP at 0, as the observer sees it: exact out of the max it knew, else as shared.
pub(super) fn fainted_hp(hp: Hp) -> Hp {
    match hp {
        Hp::Exact { max, .. } => Hp::Exact { hp: 0, max },
        Hp::Percent(_) => Hp::Percent(0),
        Hp::Pixels(_) => Hp::Pixels(0),
    }
}
