//! A client's fold of the public events (DESIGN.md §48.4.5, E3): one observer's model of a
//! battle built from its copies of the events alone, which must equal the engine's view at every
//! request (`fold_diffs`). A difference is a public fact the events leave out or tell wrong, or
//! one the view reads from elsewhere.
//!
//! E3a folds what the views read off the battle itself — who stands where, the members seen,
//! species, level, gender, HP, a faint, status, stat stages, Terastallization, the side and
//! field conditions — as a spectator sees it, an Illusion's included (E3b). A Pokémon on the
//! field is the one at the position an event names (two shown as one stand apart); one off it,
//! the one with its id, as it was last seen.

use std::collections::{BTreeMap, BTreeSet};

use pokemon_battle_engine::dex::PokemonType;
use pokemon_battle_engine::events::{
    BattleEvent, BlockReason, CantReason, Cause, Details, EventRecord, FailReason, Lasts,
    OwnMember, PokemonAt, PreviewSheet,
};
use pokemon_battle_engine::ids::{
    AbilityId, ItemId, MoveId, PokemonId, PositionId, SideId, SpeciesId,
};
use pokemon_battle_engine::state::{
    BattlePhase, Gender, NonVolatileStatus, Stat, TerrainKind, VolatileConditionKind, WeatherKind,
};
use pokemon_battle_engine::view::{BattleView, Hp, Observer, PokemonView, Seen};

use super::scenario::{Compiled, ReplayReport};

const STATS: [Stat; 7] = [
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
struct Member {
    id: PokemonId,
    side: SideId,
    species: Option<SpeciesId>,
    /// The species it shows off the field: the one it came in as, or took for good.
    own_species: Option<SpeciesId>,
    level: u8,
    gender: Gender,
    hp: Hp,
    fainted: bool,
    status: Option<NonVolatileStatus>,
    /// Its stat stages: on the field, and as it left (what Baton Pass hands on).
    stages: [i8; 7],
    terastallized: Option<PokemonType>,
    beliefs: Beliefs,
    /// The volatiles seen on it, each with how long it is seen to last.
    volatiles: Vec<(VolatileConditionKind, Lasts)>,
    /// The ones it left the field with: what Baton Pass hands on.
    left_with: Vec<(VolatileConditionKind, Lasts)>,
    /// This stay on the field: the moves it shows during it are its id's when it leaves, its
    /// holder's when an Illusion it was drops.
    stay: u32,
    /// Transformed into the one seen as this id, with the uses seen of the moves it took.
    transformed: Option<(PokemonId, Vec<(MoveId, u16)>)>,
    /// Transformed into one of the observer's own side: the moves it took, all of them in their
    /// order (the event names them).
    took: Option<Vec<MoveId>>,
    /// The move Mimic put in Mimic's place, with its uses.
    mimicked: Option<(MoveId, u16)>,
    /// Its move slots with their PP, to the side that knows it (its latest `MemberState`).
    slots: Option<Vec<(MoveId, u8, u8)>>,
}

/// A move seen of the Pokémon seen as `shown`, during `stay` while it lasts.
#[derive(Debug, Clone, PartialEq)]
struct MoveRecord {
    shown: PokemonId,
    stay: Option<u32>,
    move_id: MoveId,
    uses: u16,
}

/// What the observer believes of a Pokémon's ability and item, by the one seen (`Knowledge`'s
/// `Revealed`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Beliefs {
    /// Its item: none unknown; `Some(None)` seen lost.
    item: Option<Option<ItemId>>,
    /// The item last seen lost: at work after, it shows nothing new.
    lost: Option<ItemId>,
    shown_ability: Option<AbilityId>,
    /// Its own: the one it came in with, while unchanged since.
    own_ability: Option<AbilityId>,
    ability_changed: bool,
    /// The parts shown since it came in: an Illusion's holder unmasked takes them back.
    ability_set: bool,
    item_set: bool,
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

    fn ability_shown(&mut self, ability: AbilityId) {
        self.shown_ability = Some(ability);
        if !self.ability_changed {
            self.own_ability = Some(ability);
        }
        self.ability_set = true;
    }

    fn own_ability_shown(&mut self, ability: AbilityId) {
        self.shown_ability = Some(ability);
        self.own_ability = Some(ability);
        self.ability_changed = false;
        self.ability_set = true;
    }

    fn ability_replaced(&mut self, old: Option<AbilityId>, new: Option<AbilityId>) {
        if !self.ability_changed && old.is_some() {
            self.own_ability = old;
        }
        self.shown_ability = new;
        self.ability_changed = true;
        self.ability_set = true;
    }

    fn item_shown(&mut self, item: ItemId) {
        self.item = Some(Some(item));
        self.item_set = true;
    }

    fn item_acted(&mut self, item: ItemId) {
        if self.lost != Some(item) {
            self.item = Some(Some(item));
        }
        self.item_set = true;
    }

    fn item_lost(&mut self, item: ItemId) {
        self.item = Some(None);
        self.lost = Some(item);
        self.item_set = true;
    }
}

impl Member {
    fn new(id: PokemonId, side: SideId, details: &Details, beliefs: Beliefs) -> Self {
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
    fn leave(&mut self) {
        self.species = self.own_species;
        self.beliefs = self.beliefs.back();
        self.left_with = std::mem::take(&mut self.volatiles);
    }

    /// It acts (a move, a `cant`): the volatiles seen to last until then end.
    fn act(&mut self) {
        self.volatiles
            .retain(|(_, lasts)| *lasts != Lasts::UntilItActs);
    }
}

/// One observer's battle, folded from its events.
#[derive(Debug, Clone, Default)]
pub struct Fold {
    /// The side the observer knows in full, if any.
    own: Option<SideId>,
    /// Each side's team size as the battle starts.
    team_size: [Option<u8>; 2],
    /// Each side's faints seen less its revivals: one a disguise took counts as one more, as a
    /// client counts the `faint` lines.
    fainted: [usize; 2],
    turn: u32,
    /// The Pokémon on the field, by position.
    active: BTreeMap<PositionId, Member>,
    /// The members seen off the field, as last seen.
    bench: BTreeMap<PokemonId, Member>,
    /// What was seen of a member off the field before one came in as it: back as an Illusion it
    /// was drops (what was seen of the one it showed holds).
    shadowed: BTreeMap<PokemonId, Member>,
    /// The ids two Pokémon on the field have shown at once (an Illusion beside its disguise).
    twins: BTreeSet<PokemonId>,
    /// The moves seen, in the order first seen.
    moves: Vec<MoveRecord>,
    /// The last stay begun.
    stays: u32,
    /// The ids an open team sheet showed every move of.
    sheets: BTreeSet<PokemonId>,
    /// The moves the observer's own took by Transform, by the one they took them from.
    copied: Vec<(PokemonId, MoveId)>,
    /// The members the team preview showed, side by side.
    previewed: [Vec<PreviewSheet>; 2],
    /// Side and field conditions by their `Debug` names, for sets (the kinds are not `Ord`).
    side_conditions: [BTreeSet<String>; 2],
    weather: Option<WeatherKind>,
    terrain: Option<TerrainKind>,
    field: BTreeSet<String>,
}

fn key(kind: impl std::fmt::Debug) -> String {
    format!("{kind:?}")
}

/// HP at 0, as the observer sees it: exact out of the max it knew, else as shared.
fn fainted_hp(hp: Hp) -> Hp {
    match hp {
        Hp::Exact { max, .. } => Hp::Exact { hp: 0, max },
        Hp::Percent(_) => Hp::Percent(0),
        Hp::Pixels(_) => Hp::Pixels(0),
    }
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
    fn member(&mut self, named: PokemonAt) -> Option<&mut Member> {
        match named.at {
            Some(position) => self
                .active
                .get_mut(&position)
                .filter(|member| member.id == named.pokemon),
            None => self.bench.get_mut(&named.pokemon),
        }
    }

    fn get(&self, named: PokemonAt) -> Option<&Member> {
        match named.at {
            Some(position) => self.active.get(&position),
            None => self.bench.get(&named.pokemon),
        }
    }

    /// The Pokémon at `position` leaves the field, as `change` leaves it: what it took by
    /// Transform or Mimic goes, what it showed is its id's.
    fn leave(&mut self, position: Option<PositionId>, change: impl FnOnce(&mut Member)) {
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
    fn arrive(&mut self, position: PositionId, mut member: Member) {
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

    /// Adds `uses` to the record of `move_id` seen as `shown`'s during `stay`.
    fn bump(&mut self, shown: PokemonId, stay: Option<u32>, move_id: MoveId, uses: u16) {
        match self.moves.iter_mut().find(|record| {
            record.shown == shown && record.stay == stay && record.move_id == move_id
        }) {
            Some(record) => record.uses = record.uses.saturating_add(uses),
            None => self.moves.push(MoveRecord {
                shown,
                stay,
                move_id,
                uses,
            }),
        }
    }

    /// The Pokémon an event names showed `move_id` as one it has, `uses` of it by its own action
    /// (`Knowledge::note_move`): one it took by Transform is its target's too.
    fn note(&mut self, named: PokemonAt, move_id: MoveId, uses: u16) {
        let Some(member) = self.member(named) else {
            return;
        };
        if let Some((into, taken)) = &mut member.transformed {
            let into = *into;
            match taken.iter_mut().find(|(id, _)| *id == move_id) {
                Some((_, seen)) => *seen = seen.saturating_add(uses),
                None => taken.push((move_id, uses)),
            }
            self.bump(into, None, move_id, 0);
            return;
        }
        if let Some((mimicked, seen)) = &mut member.mimicked
            && *mimicked == move_id
        {
            *seen = seen.saturating_add(uses);
            return;
        }
        let (shown, stay) = (member.id, member.stay);
        self.bump(shown, Some(stay), move_id, uses);
    }

    /// The moves seen as `shown`'s own, each once in the order first seen, with their uses.
    fn distinct(&self, shown: PokemonId) -> Vec<(MoveId, u16)> {
        let mut moves: Vec<(MoveId, u16)> = Vec::new();
        for record in self.moves.iter().filter(|record| record.shown == shown) {
            match moves.iter_mut().find(|(id, _)| *id == record.move_id) {
                Some((_, uses)) => *uses = uses.saturating_add(record.uses),
                None => moves.push((record.move_id, record.uses)),
            }
        }
        moves
    }

    /// The moves the observer knows `member` has (`Knowledge::moves_seen`): transformed, its
    /// target's known ones with its own uses, then the ones it used no one had shown; Mimic's copy
    /// in Mimic's place.
    fn moves_seen(&self, member: &Member) -> Vec<(MoveId, u16)> {
        // Transformed into one of the observer's own: the moves it took, as its slots are — a
        // move Mimic copied in Mimic's — each with its uses since (`Knowledge::observed_uses`).
        if let (Some(took), Some((_, taken))) = (&member.took, &member.transformed) {
            return took
                .iter()
                .map(|&move_id| {
                    let move_id = match member.mimicked {
                        Some((mimicked, _)) if move_id == MoveId::MIMIC => mimicked,
                        _ => move_id,
                    };
                    let uses = taken
                        .iter()
                        .find(|(id, _)| *id == move_id)
                        .map_or(0, |(_, uses)| *uses);
                    (move_id, uses)
                })
                .collect();
        }
        let owner = member
            .transformed
            .as_ref()
            .map_or(member.id, |(into, _)| *into);
        let listed = self.distinct(owner);
        let mut seen: Vec<(MoveId, u16)> = Vec::new();
        for &(move_id, uses) in &listed {
            seen.push(match (&member.transformed, member.mimicked) {
                (Some((_, taken)), _) => (
                    move_id,
                    taken
                        .iter()
                        .find(|(id, _)| *id == move_id)
                        .map_or(0, |(_, uses)| *uses),
                ),
                (None, Some(mimicked)) if move_id == MoveId::MIMIC => mimicked,
                _ => (move_id, uses),
            });
        }
        match (&member.transformed, member.mimicked) {
            (Some((_, taken)), _) => {
                for &(move_id, uses) in taken {
                    if !listed.iter().any(|(id, _)| *id == move_id) {
                        seen.push((move_id, uses));
                    }
                }
            }
            (None, Some(mimicked)) if !listed.iter().any(|(id, _)| *id == MoveId::MIMIC) => {
                seen.push(mimicked);
            }
            _ => {}
        }
        // Then those the observer's own took from it by Transform — Mimic's copy standing in
        // Mimic's place.
        for &(from, move_id) in &self.copied {
            let replaced = move_id == MoveId::MIMIC && member.mimicked.is_some();
            if from == owner && !replaced && !seen.iter().any(|(id, _)| *id == move_id) {
                seen.push((move_id, 0));
            }
        }
        seen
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
    fn sheet_beliefs(&self, side: SideId, species: Option<SpeciesId>) -> Beliefs {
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

    fn apply(&mut self, event: &BattleEvent) {
        match *event {
            BattleEvent::Previewed { side, sheet } => self.previewed[side.index()].push(sheet),
            BattleEvent::TeamSize { side, size } => self.team_size[side.index()] = Some(size),
            // Its side's state of a member (at the start, at every request): all of it, as it is.
            BattleEvent::MemberState { side, member } => {
                let standing = self
                    .active
                    .values_mut()
                    .find(|known| known.side == side && known.id == member.pokemon);
                let off_field = standing.is_none();
                let known = match standing {
                    Some(known) => known,
                    None => self.bench.entry(member.pokemon).or_insert_with(|| {
                        Member::new(member.pokemon, side, &member.details, Beliefs::default())
                    }),
                };
                known.species = member.details.species;
                known.level = member.details.level;
                known.gender = member.details.gender;
                known.hp = member.details.hp;
                known.status = member.details.status;
                known.terastallized = member.details.terastallized;
                known.fainted = member.fainted;
                known.beliefs.item = Some(member.item);
                let OwnMember { ability, .. } = member;
                known.beliefs.shown_ability = Some(ability);
                // Not yet seen on the field (a lead at the start too), the ability it has is its
                // own: the one it comes in with.
                if off_field {
                    known.beliefs.own_ability = Some(ability);
                }
                known.slots = Some(member.moves.into_iter().flatten().collect());
                known.stages = member.stages;
                known.volatiles = member
                    .volatiles
                    .iter()
                    .map(|kind| (kind, Lasts::UntilEnded))
                    .collect();
            }
            BattleEvent::TurnStarted { turn } => self.turn = turn,
            BattleEvent::SwitchedIn {
                pokemon,
                side,
                ref details,
                ..
            } => {
                self.leave(pokemon.at, |_| {});
                // Seen again, standing: not fainted — one seen fainting was an Illusion's holder in
                // its guise, and an unmasking later leaves the one it showed so (`Knowledge`,
                // R-M10-47, R-M11-322). The faint stays counted: the side's left are those not seen
                // to fall.
                let seen = self.bench.remove(&pokemon.pokemon).map(|mut seen| {
                    seen.fainted = false;
                    seen
                });
                // Off the field as last seen; or, while a disguise stands as it, as it was seen
                // before the disguise came in (its record stashed then); else its sheet.
                let beliefs = match (&seen, self.shadowed.get(&pokemon.pokemon)) {
                    (Some(seen), _) | (None, Some(seen)) => seen.beliefs,
                    (None, None) => self.sheet_beliefs(side, details.species),
                };
                let slots = seen.as_ref().and_then(|seen| seen.slots.clone());
                if let Some(seen) = seen {
                    self.shadowed.insert(pokemon.pokemon, seen);
                }
                if let Some(position) = pokemon.at {
                    let mut member = Member::new(pokemon.pokemon, side, details, beliefs);
                    member.slots = slots;
                    self.arrive(position, member);
                }
                let shown = self
                    .active
                    .values()
                    .filter(|member| member.id == pokemon.pokemon)
                    .count();
                if shown > 1 {
                    self.twins.insert(pokemon.pokemon);
                }
            }
            BattleEvent::Left { pokemon } => {
                self.shadowed.remove(&pokemon.pokemon);
                self.leave(pokemon.at, |_| {});
            }
            // As it fell, its Tera too (the faint ends it with no line): the observer cannot
            // tell one that fell in another's guise.
            BattleEvent::Fainted { pokemon } => {
                if let Some(side) = self.get(pokemon).map(|member| member.side) {
                    self.fainted[side.index()] += 1;
                }
                self.shadowed.remove(&pokemon.pokemon);
                let own = self.own;
                self.leave(pokemon.at, |member| {
                    member.fainted = true;
                    member.hp = fainted_hp(member.hp);
                    member.status = None;
                    // Its side sees the faint end it (`delete pokemon.terastallized`).
                    if own == Some(member.side) {
                        member.terastallized = None;
                    }
                });
            }
            BattleEvent::Revived { pokemon, side, hp } => {
                self.fainted[side.index()] = self.fainted[side.index()].saturating_sub(1);
                if let Some(member) = self.member(pokemon) {
                    member.fainted = false;
                    member.hp = hp;
                    member.status = None;
                }
            }
            // The one standing there was the holder. The disguise is as it was seen as itself, or
            // as it showed itself, but for the Tera, which was the holder's.
            BattleEvent::IllusionEnded {
                disguise,
                pokemon,
                ref details,
            } => {
                let Some(position) = pokemon.at else {
                    return;
                };
                let Some(shown) = self.active.get(&position).cloned() else {
                    return;
                };
                // Its own side saw it as itself all along: only the ability shows.
                if shown.id == pokemon.pokemon {
                    if let Some(member) = self.member(pokemon) {
                        member.beliefs.ability_shown(AbilityId::ILLUSION);
                    }
                    return;
                }
                // What it showed in the disguise is its own (`Knowledge::unmask`); `-end|…|
                // Illusion` names its ability.
                let own = match self.bench.remove(&pokemon.pokemon) {
                    Some(member) => member.beliefs,
                    None => self.sheet_beliefs(shown.side, details.species),
                };
                let mut holder = Member::new(pokemon.pokemon, shown.side, details, own);
                holder.stages = shown.stages;
                holder.volatiles = shown.volatiles.clone();
                let worn = shown.beliefs;
                if worn.ability_set {
                    holder.beliefs.shown_ability = worn.shown_ability;
                    holder.beliefs.ability_changed = worn.ability_changed;
                    if !worn.ability_changed {
                        holder.beliefs.own_ability = worn.shown_ability;
                    }
                }
                if worn.item_set {
                    holder.beliefs.item = worn.item;
                    holder.beliefs.lost = worn.lost;
                }
                holder.beliefs.ability_shown(AbilityId::ILLUSION);
                // What a holder showed beside its twin is as ambiguous as the twin's.
                if self.twins.contains(&disguise.pokemon) {
                    self.twins.insert(pokemon.pokemon);
                }
                holder.transformed = shown.transformed.clone();
                holder.took = shown.took.clone();
                holder.mimicked = shown.mimicked;
                // What it showed in the disguise is its own.
                for record in &mut self.moves {
                    if record.stay == Some(shown.stay) {
                        record.shown = pokemon.pokemon;
                        record.stay = None;
                    }
                }
                self.arrive(position, holder);
                // The disguise is as it was seen as itself — off the field while the holder stood
                // as it (beside it, as two of one), or before the holder came in — or else as it
                // showed itself; what it is believed of its sheet, if anything.
                let sheet = self.sheet_beliefs(shown.side, shown.own_species);
                let shadowed = self.shadowed.remove(&disguise.pokemon);
                let mut seen = match self.bench.remove(&disguise.pokemon).or(shadowed) {
                    Some(seen) => seen,
                    None => {
                        let mut seen = shown;
                        seen.leave();
                        seen.beliefs = sheet;
                        seen
                    }
                };
                seen.terastallized = None;
                self.bench.insert(disguise.pokemon, seen);
            }
            BattleEvent::PositionsSwapped {
                pokemon: [first, second],
                ..
            } => {
                if let (Some(a), Some(b)) = (first.at, second.at)
                    && let (Some(one), Some(other)) =
                        (self.active.remove(&a), self.active.remove(&b))
                {
                    self.active.insert(a, other);
                    self.active.insert(b, one);
                }
            }
            BattleEvent::Damaged { pokemon, hp, .. }
            | BattleEvent::Healed { pokemon, hp, .. }
            | BattleEvent::HpSet { pokemon, hp, .. } => {
                if let Some(member) = self.member(pokemon) {
                    member.hp = hp;
                }
            }
            BattleEvent::StatusApplied {
                pokemon, status, ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.status = Some(status);
                }
            }
            BattleEvent::StatusCured { pokemon, .. } => {
                if let Some(member) = self.member(pokemon) {
                    member.status = None;
                }
            }
            BattleEvent::StatStageChanged {
                pokemon,
                stat,
                stage,
                ..
            } => {
                let index = STATS.iter().position(|s| *s == stat).expect("a stat");
                if let Some(member) = self.member(pokemon) {
                    member.stages[index] = stage;
                }
            }
            // It takes its target's species and stages (Showdown `transformInto`).
            BattleEvent::Transformed { pokemon, into, .. } => {
                if let Some(target) = self.get(into).cloned()
                    && let Some(member) = self.member(pokemon)
                {
                    member.species = target.species;
                    member.stages = target.stages;
                }
            }
            BattleEvent::FormeChanged {
                pokemon,
                species,
                permanent,
                ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.species = Some(species);
                    if permanent {
                        member.own_species = Some(species);
                    }
                }
            }
            BattleEvent::MegaEvolved {
                pokemon, species, ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.species = Some(species);
                    member.own_species = Some(species);
                }
            }
            BattleEvent::Terastallized {
                pokemon, tera_type, ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.terastallized = Some(tera_type);
                }
            }
            BattleEvent::VolatilesPassed {
                from,
                to,
                stages,
                kinds,
            } => {
                let Some(left) = self.get(from).cloned() else {
                    return;
                };
                if let Some(member) = self.member(to) {
                    if stages {
                        member.stages = left.stages;
                    }
                    for (kind, lasts) in left.left_with {
                        if kinds.contains(kind)
                            && !member.volatiles.iter().any(|(on, _)| *on == kind)
                        {
                            member.volatiles.push((kind, lasts));
                        }
                    }
                }
            }
            BattleEvent::VolatileStarted {
                pokemon,
                kind,
                lasts,
            } => {
                if let Some(member) = self.member(pokemon)
                    && !member.volatiles.iter().any(|(on, _)| *on == kind)
                {
                    member.volatiles.push((kind, lasts));
                }
            }
            BattleEvent::VolatileEnded { pokemon, kind } => {
                if let Some(member) = self.member(pokemon) {
                    member.volatiles.retain(|(on, _)| *on != kind);
                }
            }
            // An action: a move of its own (not Magic Coat's or Magic Bounce's reflection, which
            // runs no BeforeMove), or a `cant`. Focus Punch's focus is seen gone as it is used.
            BattleEvent::MoveUsed {
                user,
                move_id,
                called_by,
                ..
            } => {
                let reflected = matches!(
                    called_by,
                    Some(Cause::Move {
                        move_id: MoveId::MAGIC_COAT,
                        ..
                    }) | Some(Cause::Ability {
                        ability: AbilityId::MAGIC_BOUNCE,
                        ..
                    })
                );
                if let Some(member) = self.member(user)
                    && !reflected
                {
                    member.act();
                    if move_id == MoveId::FOCUS_PUNCH && called_by.is_none() {
                        member
                            .volatiles
                            .retain(|(on, _)| *on != VolatileConditionKind::FocusPunch);
                    }
                }
            }
            BattleEvent::CantMove {
                pokemon, reason, ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.act();
                    if reason == CantReason::LostFocus {
                        member
                            .volatiles
                            .retain(|(on, _)| *on != VolatileConditionKind::FocusPunch);
                    }
                }
            }
            BattleEvent::MoveFailed {
                user,
                move_id: MoveId::SHELL_TRAP,
                ..
            } => {
                if let Some(member) = self.member(user) {
                    member
                        .volatiles
                        .retain(|(on, _)| *on != VolatileConditionKind::ShellTrap);
                }
            }
            BattleEvent::TurnEnded => {
                for member in self.active.values_mut() {
                    member
                        .volatiles
                        .retain(|(_, lasts)| *lasts != Lasts::ForTheTurn);
                }
            }
            BattleEvent::WeatherChanged { weather } => self.weather = weather,
            BattleEvent::TerrainChanged { terrain } => self.terrain = terrain,
            BattleEvent::FieldConditionStarted { kind } => {
                self.field.insert(key(kind));
            }
            BattleEvent::FieldConditionEnded { kind } => {
                self.field.remove(&key(kind));
            }
            BattleEvent::SideConditionStarted { side, kind }
            | BattleEvent::SideConditionLayered { side, kind, .. } => {
                self.side_conditions[side.index()].insert(key(kind));
            }
            BattleEvent::SideConditionEnded { side, kind } => {
                self.side_conditions[side.index()].remove(&key(kind));
            }
            BattleEvent::SideConditionsSwapped => self.side_conditions.swap(0, 1),
            _ => {}
        }
        self.learn(event);
    }

    /// The beliefs of the Pokémon an event names.
    fn beliefs(&mut self, named: PokemonAt) -> Option<&mut Beliefs> {
        self.member(named).map(|member| &mut member.beliefs)
    }

    /// What `event` shows of abilities and items (the disclosures' table, §47.0 item 12): its
    /// sources (`Cause`, which an event names where it shows them or they were shown), and its
    /// own.
    fn learn(&mut self, event: &BattleEvent) {
        for cause in causes(event) {
            match cause {
                Cause::Ability { pokemon, ability } => {
                    if let Some(beliefs) = self.beliefs(pokemon) {
                        beliefs.ability_shown(ability);
                    }
                }
                Cause::Item { pokemon, item } => {
                    // Sticky Barb's damage to its own holder names it, whatever it lost before.
                    let own_barb = item == ItemId::STICKY_BARB
                        && matches!(event, BattleEvent::Damaged { pokemon: hurt, .. } if *hurt == pokemon);
                    if let Some(beliefs) = self.beliefs(pokemon) {
                        if own_barb {
                            beliefs.item_shown(item);
                        } else {
                            beliefs.item_acted(item);
                        }
                    }
                }
                _ => {}
            }
        }
        let shown = |fold: &mut Self, named: PokemonAt, learn: &dyn Fn(&mut Beliefs)| {
            if let Some(beliefs) = fold.beliefs(named) {
                learn(beliefs);
            }
        };
        match *event {
            BattleEvent::AbilityShown { pokemon, ability } => {
                shown(self, pokemon, &|b| b.ability_shown(ability));
            }
            BattleEvent::AbilityChanged {
                pokemon,
                ability,
                previous,
                ..
            } => match previous {
                None => shown(self, pokemon, &|b| b.own_ability_shown(ability)),
                Some(old) => shown(self, pokemon, &|b| {
                    b.ability_replaced(Some(old), Some(ability))
                }),
            },
            BattleEvent::AbilitiesSwapped {
                source,
                target,
                abilities,
            } => match abilities {
                Some((mine, theirs)) => {
                    shown(self, source, &|b| {
                        b.ability_replaced(Some(mine), Some(theirs))
                    });
                    shown(self, target, &|b| {
                        b.ability_replaced(Some(theirs), Some(mine))
                    });
                }
                None => {
                    shown(self, source, &|b| b.ability_replaced(None, None));
                    shown(self, target, &|b| b.ability_replaced(None, None));
                }
            },
            BattleEvent::CantMove {
                pokemon,
                reason: CantReason::Truant,
                ..
            } => shown(self, pokemon, &|b| b.ability_shown(AbilityId::TRUANT)),
            BattleEvent::MoveFailed {
                reason: FailReason::Ability { holder, ability },
                ..
            } => shown(self, holder, &|b| b.ability_shown(ability)),
            BattleEvent::MoveBlocked {
                target,
                reason: BlockReason::Ability(ability),
                ..
            } => shown(self, target, &|b| b.ability_shown(ability)),
            BattleEvent::MoveBlocked {
                target,
                reason: BlockReason::Item(item),
                ..
            } => shown(self, target, &|b| b.item_shown(item)),
            BattleEvent::ItemShown { pokemon, item, .. }
            | BattleEvent::ItemGained { pokemon, item, .. }
            | BattleEvent::MegaEvolved {
                pokemon,
                stone: Some(item),
                ..
            }
            | BattleEvent::ZPowered {
                pokemon,
                crystal: Some(item),
                ..
            } => shown(self, pokemon, &|b| b.item_shown(item)),
            BattleEvent::ItemActivated { pokemon, item } => {
                shown(self, pokemon, &|b| b.item_acted(item));
            }
            BattleEvent::ItemRemoved { pokemon, item, .. } => {
                shown(self, pokemon, &|b| b.item_lost(item));
            }
            // Its ability is `into`'s, as known of it (no line); its moves are the ones known of
            // `into` (Gen 1: of the one `into` itself took them from).
            BattleEvent::Transformed {
                pokemon,
                into,
                moves,
                ..
            } => {
                // Its side sees the ability it took (in its next state); it knows every move it
                // took, as the moves of their owner — `into`, or the one `into` took them from.
                let owner = self
                    .get(into)
                    .and_then(|member| member.transformed.as_ref().map(|(owner, _)| *owner))
                    .unwrap_or(into.pokemon);
                let own_side = self
                    .get(pokemon)
                    .is_some_and(|member| self.own == Some(member.side));
                if own_side {
                    for move_id in moves.into_iter().flatten() {
                        if !self.copied.contains(&(owner, move_id)) {
                            self.copied.push((owner, move_id));
                        }
                    }
                } else {
                    let theirs = self
                        .get(into)
                        .and_then(|member| member.beliefs.shown_ability);
                    shown(self, pokemon, &|b| {
                        b.shown_ability = theirs;
                        b.ability_changed = true;
                        b.ability_set = true;
                    });
                }
                // Into one of the observer's own (the moves' owner): the moves it took are the
                // ones named.
                let owners_own = self
                    .active
                    .values()
                    .chain(self.bench.values())
                    .find(|member| member.id == owner)
                    .is_some_and(|member| self.own == Some(member.side));
                let took = (!own_side && owners_own && moves.iter().any(Option::is_some))
                    .then(|| moves.into_iter().flatten().collect());
                // The moves it took replace its own, a copy Mimic made among them.
                if let Some(member) = self.member(pokemon) {
                    member.transformed = Some((owner, Vec::new()));
                    member.took = took;
                    member.mimicked = None;
                }
            }
            // The moves an event shows (the disclosures' `MoveUsed`, `MoveShown`, `MoveCopied`).
            BattleEvent::MoveUsed {
                user,
                own_move: Some(own),
                ..
            } => self.note(user, own, 1),
            BattleEvent::MoveUsed {
                user,
                move_id,
                called_by:
                    Some(Cause::Move {
                        move_id: MoveId::SLEEP_TALK,
                        ..
                    }),
                ..
            } => self.note(user, move_id, 0),
            BattleEvent::CantMove {
                pokemon,
                reason,
                move_id: Some(move_id),
            } if reason != CantReason::LostFocus => self.note(pokemon, move_id, 0),
            // A PP change with a cause names the move to everyone (Spite, a Leppa Berry, Grudge);
            // one without is the PP its own side saw it spend (`PpSpent`, rendered to that side
            // alone), which shows no one else anything — a transformed one's Max Move spends its
            // target's move unseen (`Knowledge::note_move` takes the moves shown to all).
            BattleEvent::MoveRevealed {
                pokemon, move_id, ..
            }
            | BattleEvent::PpChanged {
                pokemon,
                move_id,
                cause: Some(_),
                ..
            } => self.note(pokemon, move_id, 0),
            // A turn-start charge names its move (`-singleturn|p|move: Focus Punch`).
            BattleEvent::VolatileStarted { pokemon, kind, .. } => {
                let charged = match kind {
                    VolatileConditionKind::FocusPunch => Some(MoveId::FOCUS_PUNCH),
                    VolatileConditionKind::ShellTrap => Some(MoveId::SHELL_TRAP),
                    VolatileConditionKind::BeakBlast => Some(MoveId::BEAK_BLAST),
                    _ => None,
                };
                if let Some(move_id) = charged {
                    self.note(pokemon, move_id, 0);
                }
            }
            // Sketch becomes the move for good; Mimic's stands in its place for the stay.
            BattleEvent::MoveCopied {
                pokemon,
                move_id,
                by: MoveId::SKETCH,
                ..
            } => {
                let Some(member) = self.member(pokemon) else {
                    return;
                };
                // Every record of its Sketch (one per stay, the sheet's among them): the move, its
                // uses gone (`Knowledge` keeps one record a move).
                let shown = member.id;
                let mut sketched = false;
                for record in &mut self.moves {
                    if record.shown == shown && record.move_id == MoveId::SKETCH {
                        record.move_id = move_id;
                        record.uses = 0;
                        sketched = true;
                    }
                }
                if !sketched {
                    self.note(pokemon, move_id, 0);
                }
            }
            BattleEvent::MoveCopied {
                pokemon,
                move_id,
                drawn_from,
                ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.mimicked = Some((move_id, 0));
                }
                if let Some(from) = drawn_from {
                    self.note(from, move_id, 0);
                }
            }
            // A forme for good brings its own ability, unnamed (but Disguise's, Ice Face's).
            BattleEvent::FormeChanged {
                pokemon,
                permanent: true,
                keeps_ability: false,
                ..
            } => shown(self, pokemon, &|b| {
                b.own_ability = None;
                b.ability_set = true;
            }),
            _ => {}
        }
    }
}

/// The sources an event names.
fn causes(event: &BattleEvent) -> Vec<Cause> {
    let cause = match *event {
        BattleEvent::MoveUsed { called_by, .. } => called_by,
        BattleEvent::MoveRevealed { cause, .. }
        | BattleEvent::MoveReflected { cause, .. }
        | BattleEvent::MoveRedirected { cause, .. }
        | BattleEvent::PpChanged { cause, .. }
        | BattleEvent::StatusApplied { cause, .. }
        | BattleEvent::StatStageChanged { cause, .. }
        | BattleEvent::StatChangeBlocked { cause, .. }
        | BattleEvent::StatusBlocked { cause, .. }
        | BattleEvent::VolatileBlocked { cause, .. }
        | BattleEvent::TypesChanged { cause, .. }
        | BattleEvent::TypeAdded { cause, .. }
        | BattleEvent::Endured { cause, .. }
        | BattleEvent::DragBlocked { cause, .. }
        | BattleEvent::Transformed { cause, .. }
        | BattleEvent::FormeChanged { cause, .. }
        | BattleEvent::AbilityChanged { cause, .. }
        | BattleEvent::ItemShown { cause, .. }
        | BattleEvent::ItemGained { cause, .. }
        | BattleEvent::Damaged { cause, .. }
        | BattleEvent::Healed { cause, .. }
        | BattleEvent::HpSet { cause, .. } => cause,
        _ => None,
    };
    cause.into_iter().collect()
}

/// `pokemon`'s fields as the view shows them and as `member` folded them; the stages are none
/// off the field.
fn member_fields(
    pokemon: &PokemonView<'_>,
    member: &Member,
    on_field: bool,
) -> [(&'static str, String, String); 12] {
    let stages: [i8; 7] = STATS.map(|stat| pokemon.boost(stat));
    let folded_stages = if on_field { member.stages } else { [0; 7] };
    [
        (
            "id",
            format!("{:?}", pokemon.id()),
            format!("{:?}", member.id),
        ),
        (
            "species",
            format!("{:?}", pokemon.species()),
            format!("{:?}", member.species),
        ),
        (
            "level",
            pokemon.level().to_string(),
            member.level.to_string(),
        ),
        (
            "gender",
            format!("{:?}", pokemon.gender()),
            format!("{:?}", member.gender),
        ),
        (
            "hp",
            format!("{:?}", pokemon.hp()),
            format!("{:?}", member.hp),
        ),
        (
            "fainted",
            pokemon.fainted().to_string(),
            member.fainted.to_string(),
        ),
        (
            "status",
            format!("{:?}", pokemon.status()),
            format!("{:?}", member.status),
        ),
        (
            "stages",
            format!("{stages:?}"),
            format!("{folded_stages:?}"),
        ),
        (
            "terastallized",
            format!("{:?}", pokemon.terastallized()),
            format!("{:?}", member.terastallized),
        ),
        (
            "item",
            format!("{:?}", pokemon.item()),
            format!(
                "{:?}",
                match member.beliefs.item {
                    Some(Some(item)) => Seen::Known(item),
                    Some(None) => Seen::KnownNone,
                    None => Seen::Unknown,
                }
            ),
        ),
        (
            "volatiles",
            {
                let mut seen: Vec<String> = pokemon.volatiles().iter().map(key).collect();
                seen.sort();
                format!("{seen:?}")
            },
            {
                let mut folded: Vec<String> = if on_field {
                    member.volatiles.iter().map(|(kind, _)| key(kind)).collect()
                } else {
                    Vec::new()
                };
                folded.sort();
                format!("{folded:?}")
            },
        ),
        (
            "ability",
            format!("{:?}", pokemon.ability()),
            format!(
                "{:?}",
                member
                    .beliefs
                    .shown_ability
                    .map_or(Seen::Unknown, Seen::Known)
            ),
        ),
    ]
}

/// `pokemon`'s moves as the view shows them and as `member` folded them: each with its
/// observed uses, and whether they are all its moves.
fn move_fields(fold: &Fold, pokemon: &PokemonView<'_>, member: &Member) -> (String, String) {
    let moves = pokemon.moves();
    // To its side: its slots, with their PP and the uses everyone saw.
    if let Some(slots) = &member.slots {
        let viewed: Vec<String> = moves
            .revealed()
            .map(|known| {
                format!(
                    "{:?} {:?} {}",
                    known.move_id(),
                    known.pp(),
                    known.observed_uses()
                )
            })
            .collect();
        let own = fold.distinct(member.id);
        let folded: Vec<String> = slots
            .iter()
            .map(|(move_id, pp, max)| {
                // Slot by slot (`Knowledge::observed_slot_uses`): transformed, the uses since; else
                // a move Mimic copied counts the copy's, in any slot it fills; else its own.
                let find = |moves: &[(MoveId, u16)]| {
                    moves
                        .iter()
                        .find(|(id, _)| id == move_id)
                        .map_or(0, |(_, uses)| *uses)
                };
                let uses = match (&member.transformed, member.mimicked) {
                    (Some((_, taken)), _) => find(taken),
                    (None, Some((mimicked, uses))) if mimicked == *move_id => uses,
                    _ => find(&own),
                };
                format!("{move_id:?} {:?} {uses}", Seen::Known((*pp, *max)))
            })
            .collect();
        return (
            format!("{viewed:?} complete={}", moves.complete()),
            format!("{folded:?} complete=true"),
        );
    }
    let viewed: Vec<(MoveId, u16)> = moves
        .revealed()
        .map(|known| (known.move_id(), known.observed_uses()))
        .collect();
    let folded = fold.moves_seen(member);
    let owner = member
        .transformed
        .as_ref()
        .map_or(member.id, |(into, _)| *into);
    let complete = member.took.is_some()
        || fold.sheets.contains(&owner)
        || fold.copied.iter().any(|(from, _)| *from == owner)
        || folded.len() >= 4;
    (
        format!("{viewed:?} complete={}", moves.complete()),
        format!("{folded:?} complete={complete}"),
    )
}

/// Where `fold` and `view` differ, each a path with the view's value and the fold's.
pub fn fold_diffs(fold: &Fold, view: &BattleView<'_>, at: &str) -> Vec<(String, String, String)> {
    let mut diffs = Vec::new();
    let mut differ = |path: String, viewed: String, folded: String| {
        if viewed != folded {
            diffs.push((path, viewed, folded));
        }
    };
    // A battle a rule ended at the turn's end counts the next, which no event starts.
    if view.phase() != BattlePhase::Finished {
        differ(
            format!("{at}.turn"),
            view.turn().to_string(),
            fold.turn.to_string(),
        );
    }
    for side in [SideId::P1, SideId::P2] {
        let at = format!("{at}.sides[{}]", side.index());
        let side_view = view.side(side);
        for (position, standing) in side_view.active() {
            let at = format!("{at}.active[{}]", position.index());
            let folded = fold.active.get(&position);
            differ(
                at.clone(),
                format!("{:?}", standing.map(|pokemon| pokemon.id())),
                format!("{:?}", folded.map(|member| member.id)),
            );
            if let (Some(pokemon), Some(member)) = (standing, folded) {
                // Two shown as one (an Illusion beside its disguise): the view keeps what either
                // showed of its ability and item by the id they share, the fold by position —
                // the observer cannot tell, and the events name both. So with the species: the
                // view shows the holder as its disguise is now, transformed or changed in forme
                // beside it; the fold, as each position showed itself.
                let twins = fold.twins.contains(&member.id);
                for (field, viewed, folded) in member_fields(&pokemon, member, true) {
                    if twins && matches!(field, "item" | "ability" | "species") {
                        continue;
                    }
                    differ(format!("{at}.{field}"), viewed, folded);
                }
                if !twins {
                    let (viewed, folded) = move_fields(fold, &pokemon, member);
                    differ(format!("{at}.moves"), viewed, folded);
                }
            }
        }
        let team: Vec<PokemonView<'_>> = side_view.team().collect();
        let viewed: BTreeSet<PokemonId> = team.iter().map(PokemonView::id).collect();
        let standing: BTreeSet<PokemonId> = fold
            .active
            .values()
            .filter(|member| member.side == side)
            .map(|member| member.id)
            .collect();
        let folded: BTreeSet<PokemonId> = fold
            .bench
            .values()
            .filter(|member| member.side == side)
            .map(|member| member.id)
            .chain(standing.iter().copied())
            .collect();
        differ(
            format!("{at}.team"),
            format!("{viewed:?}"),
            format!("{folded:?}"),
        );
        // Off the field, as last seen (one on it is its position's).
        for pokemon in &team {
            if standing.contains(&pokemon.id()) {
                continue;
            }
            let Some(member) = fold.bench.get(&pokemon.id()) else {
                continue;
            };
            let at = format!("{at}.{:?}", pokemon.id());
            // Off the field as on it, two shown as one: what either showed of its ability, item
            // and species is as ambiguous to the fold as to the observer.
            let twins = fold.twins.contains(&member.id);
            for (field, viewed, folded) in member_fields(pokemon, member, false) {
                if twins && matches!(field, "item" | "ability" | "species") {
                    continue;
                }
                differ(format!("{at}.{field}"), viewed, folded);
            }
            if !twins {
                let (viewed, folded) = move_fields(fold, pokemon, member);
                differ(format!("{at}.moves"), viewed, folded);
            }
        }
        let fainted = fold.fainted[side.index()];
        let left =
            fold.team_size[side.index()].map(|size| usize::from(size).saturating_sub(fainted));
        differ(
            format!("{at}.pokemon_left"),
            format!("{:?}", Some(side_view.pokemon_left())),
            format!("{left:?}"),
        );
        let previewed: Vec<String> = side_view
            .previewed()
            .map(|sheet| {
                format!(
                    "{:?} {} {} {:?} {:?} {:?} {:?} {:?}",
                    sheet.species(),
                    sheet.forme_hidden(),
                    sheet.level(),
                    sheet.gender(),
                    sheet.item(),
                    sheet.ability(),
                    sheet.moves(),
                    sheet.tera_type()
                )
            })
            .collect();
        let folded_previewed: Vec<String> = fold.previewed[side.index()]
            .iter()
            .map(|sheet| {
                let PreviewSheet {
                    species,
                    forme_hidden,
                    level,
                    gender,
                    item,
                    ability,
                    moves,
                    tera_type,
                    ..
                } = *sheet;
                let moves: Option<Vec<_>> =
                    moves.map(|moves| moves.into_iter().flatten().collect());
                format!(
                    "{species:?} {forme_hidden} {level} {gender:?} {item:?} {ability:?} {:?} \
                     {tera_type:?}",
                    moves.as_deref(),
                )
            })
            .collect();
        differ(
            format!("{at}.previewed"),
            format!("{previewed:?}"),
            format!("{folded_previewed:?}"),
        );
        let conditions: BTreeSet<String> = side_view.conditions().map(key).collect();
        differ(
            format!("{at}.conditions"),
            format!("{conditions:?}"),
            format!("{:?}", fold.side_conditions[side.index()]),
        );
    }
    let field = view.field();
    differ(
        format!("{at}.field.weather"),
        format!("{:?}", field.weather()),
        format!("{:?}", fold.weather),
    );
    differ(
        format!("{at}.field.terrain"),
        format!("{:?}", field.terrain()),
        format!("{:?}", fold.terrain),
    );
    let conditions: BTreeSet<String> = field.conditions().map(key).collect();
    differ(
        format!("{at}.field.conditions"),
        format!("{conditions:?}"),
        format!("{:?}", fold.field),
    );
    diffs
}

/// Folds a replay's public events so far for each observer — the players and a spectator — and
/// compares the fold with the view.
pub(crate) fn compare_folds(report: &mut ReplayReport, checkpoint: &str, compiled: &Compiled) {
    let records: Vec<&EventRecord> = compiled
        .events
        .iter()
        .map(|(_, record)| record)
        .chain(compiled.engine.events())
        .collect();
    for (name, observer) in [
        ("spectator", Observer::Spectator),
        ("p1", Observer::Side(SideId::P1)),
        ("p2", Observer::Side(SideId::P2)),
    ] {
        let fold = Fold::of(observer, records.iter().copied());
        let view = compiled.engine.view(observer);
        let diffs = fold_diffs(&fold, &view, &format!("fold.{name}"));
        // `FOLD_DEBUG`: the events an observer whose fold differs was given, to stderr.
        if !diffs.is_empty() && std::env::var_os("FOLD_DEBUG").is_some() {
            for record in &records {
                if let Some(event) = record.seen_by(observer) {
                    eprintln!("FOLD_DEBUG {name} {checkpoint} {event:?}");
                }
            }
        }
        for (path, viewed, folded) in diffs.into_iter().take(10) {
            report
                .divergences
                .push(format!("{checkpoint}: {path} view={viewed} fold={folded}"));
        }
    }
}
