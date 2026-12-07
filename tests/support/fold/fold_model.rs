//! `Fold`: one observer's model of the battle — who stands where, a stay on the field beginning
//! and ending, what an open team sheet showed.

use std::collections::{BTreeMap, BTreeSet};

use pokemon_battle_engine::events::{EventRecord, PokemonAt, PreviewSheet};
use pokemon_battle_engine::ids::{MoveId, PokemonId, PositionId, SideId, SpeciesId};
use pokemon_battle_engine::state::{TerrainKind, WeatherKind};
use pokemon_battle_engine::view::{Observer, Seen};

use crate::support::fold::member::{Beliefs, Member, MoveRecord};

/// One observer's battle, folded from its events.
#[derive(Debug, Clone, Default)]
pub struct Fold {
    /// The side the observer knows in full, if any.
    pub(super) own: Option<SideId>,
    /// Each side's team size as the battle starts.
    pub(super) team_size: [Option<u8>; 2],
    /// Each side's faints seen less its revivals: one a disguise took counts as one more, as a
    /// client counts the `faint` lines.
    pub(super) fainted: [usize; 2],
    pub(super) turn: u32,
    /// The Pokémon on the field, by position.
    pub(super) active: BTreeMap<PositionId, Member>,
    /// The members seen off the field, as last seen.
    pub(super) bench: BTreeMap<PokemonId, Member>,
    /// What was seen of a member off the field before one came in as it: back as an Illusion it
    /// was drops (what was seen of the one it showed holds).
    pub(super) shadowed: BTreeMap<PokemonId, Member>,
    /// The ids two Pokémon on the field have shown at once (an Illusion beside its disguise).
    pub(super) twins: BTreeSet<PokemonId>,
    /// The moves seen, in the order first seen.
    pub(super) moves: Vec<MoveRecord>,
    /// The last stay begun.
    pub(super) stays: u32,
    /// The ids an open team sheet showed every move of.
    pub(super) sheets: BTreeSet<PokemonId>,
    /// The moves the observer's own took by Transform, by the one they took them from.
    pub(super) copied: Vec<(PokemonId, MoveId)>,
    /// The members the team preview showed, side by side.
    pub(super) previewed: [Vec<PreviewSheet>; 2],
    /// Side and field conditions by their `Debug` names, for sets (the kinds are not `Ord`).
    pub(super) side_conditions: [BTreeSet<String>; 2],
    pub(super) weather: Option<WeatherKind>,
    pub(super) terrain: Option<TerrainKind>,
    pub(super) field: BTreeSet<String>,
}

impl Fold {
    /// The fold of `observer`'s copies of `records`.
    pub fn of<'a>(observer: Observer, records: impl IntoIterator<Item = &'a EventRecord>) -> Self {
        let mut fold = Self {
            own: match observer {
                Observer::Side(side) => Some(side),
                Observer::Spectator => None,
            },
            ..Self::default()
        };
        for record in records {
            if let Some(event) = record.seen_by(observer) {
                fold.apply(event);
            }
        }
        fold
    }

    /// The Pokémon an event names: the one at its position, or off the field the one with its
    /// id.
    pub(super) fn member(&mut self, named: PokemonAt) -> Option<&mut Member> {
        match named.at {
            Some(position) => self
                .active
                .get_mut(&position)
                .filter(|member| member.id == named.pokemon),
            None => self.bench.get_mut(&named.pokemon),
        }
    }

    pub(super) fn get(&self, named: PokemonAt) -> Option<&Member> {
        match named.at {
            Some(position) => self.active.get(&position),
            None => self.bench.get(&named.pokemon),
        }
    }

    /// The Pokémon at `position` leaves the field, as `change` leaves it: what it took by
    /// Transform or Mimic goes, what it showed is its id's.
    pub(super) fn leave(&mut self, position: Option<PositionId>, change: impl FnOnce(&mut Member)) {
        if let Some(mut member) = position.and_then(|position| self.active.remove(&position)) {
            member.leave();
            member.transformed = None;
            member.took = None;
            member.mimicked = None;
            for record in &mut self.moves {
                if record.stay == Some(member.stay) {
                    record.stay = None;
                }
            }
            change(&mut member);
            self.bench.insert(member.id, member);
        }
    }

    /// A stay on the field begins for `pokemon` at `position`; what an open team sheet showed of
    /// it, the first time (`Knowledge::show_team_preview`).
    pub(super) fn arrive(&mut self, position: PositionId, mut member: Member) {
        self.stays += 1;
        member.stay = self.stays;
        if !self.sheets.contains(&member.id)
            && let Some(sheet) = self.sheet(member.side, member.species)
            && let Some(moves) = sheet.moves
        {
            self.sheets.insert(member.id);
            // Known from the preview on (`Knowledge::show_team_preview`): ahead of the moves seen
            // of it since — an Illusion's holder's, in its disguise.
            let sheet: Vec<MoveRecord> = moves
                .into_iter()
                .flatten()
                .map(|move_id| MoveRecord {
                    shown: member.id,
                    stay: None,
                    move_id,
                    uses: 0,
                })
                .collect();
            self.moves.splice(0..0, sheet);
        }
        self.active.insert(position, member);
    }

    /// The open team sheet of a member seen as `species`: its side's sheet of that species, by
    /// the species' number — a forme its details hide shows as its base species, which the sheet
    /// names exactly (one of a species a team, by the species clause).
    fn sheet(&self, side: SideId, species: Option<SpeciesId>) -> Option<PreviewSheet> {
        let species = species?;
        self.previewed[side.index()]
            .iter()
            .find(|sheet| sheet.moves.is_some() && sheet.species.dex == species.dex)
            .copied()
    }

    /// What an open team sheet showed of a member first seen as `species`.
    pub(super) fn sheet_beliefs(&self, side: SideId, species: Option<SpeciesId>) -> Beliefs {
        let sheet = self.sheet(side, species);
        let mut beliefs = Beliefs::default();
        if let Some(sheet) = sheet {
            let PreviewSheet { ability: shown, .. } = sheet;
            if let Seen::Known(ability) = shown {
                beliefs.shown_ability = Some(ability);
                beliefs.own_ability = Some(ability);
            }
            beliefs.item = match sheet.item {
                Seen::Known(item) => Some(Some(item)),
                Seen::KnownNone => Some(None),
                Seen::Unknown => None,
            };
        }
        beliefs
    }
}
