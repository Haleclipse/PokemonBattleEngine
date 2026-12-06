//! A client's fold of the public events (DESIGN.md §48.4.5, E3): one observer's model of a
//! battle built from its copies of the events alone, which must equal the engine's view at every
//! request (`fold_diffs`). A difference is a public fact the events leave out or tell wrong, or
//! one the view reads from elsewhere.
//!
//! E3a folds what the views read off the battle itself — who stands where, the members seen,
//! species, level, gender, HP, a faint, status, stat stages, Terastallization, the side and
//! field conditions — as a spectator sees it. The Pokémon an Illusion touched (a disguise, its
//! holder) are left out of the member-by-member comparison until E3b settles what an observer
//! knows of a disguise once it drops, and how events name one of two Pokémon shown as one.

use std::collections::{BTreeMap, BTreeSet};

use pokemon_battle_engine::dex::PokemonType;
use pokemon_battle_engine::events::{BattleEvent, Details, EventRecord};
use pokemon_battle_engine::ids::{PokemonId, PositionId, SideId, SpeciesId};
use pokemon_battle_engine::state::{
    BattlePhase, Gender, NonVolatileStatus, Stat, TerrainKind, WeatherKind,
};
use pokemon_battle_engine::view::{BattleView, Hp, Observer, PokemonView};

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
    on_field: bool,
    terastallized: Option<PokemonType>,
}

impl Member {
    fn new(side: SideId, details: &Details) -> Self {
        Self {
            side,
            species: details.species,
            own_species: details.species,
            level: details.level,
            gender: details.gender,
            hp: details.hp,
            fainted: false,
            status: details.status,
            stages: [0; 7],
            on_field: true,
            terastallized: details.terastallized,
        }
    }

    /// As it leaves the field: its own species; its stages are seen no more.
    fn leave(&mut self) {
        self.on_field = false;
        self.species = self.own_species;
    }

    /// Its stages as an observer sees them: none off the field.
    fn seen_stages(&self) -> [i8; 7] {
        if self.on_field { self.stages } else { [0; 7] }
    }
}

/// One observer's battle, folded from its events.
#[derive(Debug, Clone, Default)]
pub struct Fold {
    turn: u32,
    active: BTreeMap<PositionId, PokemonId>,
    members: BTreeMap<PokemonId, Member>,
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
        let mut fold = Self::default();
        for record in records {
            if let Some(event) = record.seen_by(observer) {
                fold.apply(event);
            }
        }
        fold
    }

    fn position_of(&self, pokemon: PokemonId) -> Option<PositionId> {
        self.active
            .iter()
            .find(|(_, standing)| **standing == pokemon)
            .map(|(position, _)| *position)
    }

    fn member(&mut self, pokemon: PokemonId) -> Option<&mut Member> {
        self.members.get_mut(&pokemon)
    }

    fn apply(&mut self, event: &BattleEvent) {
        match *event {
            BattleEvent::TurnStarted { turn } => self.turn = turn,
            BattleEvent::SwitchedIn {
                pokemon,
                side,
                position,
                ref details,
                ..
            } => {
                if let Some(previous) = self.active.insert(position, pokemon)
                    && previous != pokemon
                    && let Some(member) = self.member(previous)
                {
                    member.leave();
                }
                self.members.insert(pokemon, Member::new(side, details));
            }
            BattleEvent::Left { pokemon } => {
                if let Some(position) = self.position_of(pokemon) {
                    self.active.remove(&position);
                }
                if let Some(member) = self.member(pokemon) {
                    member.leave();
                }
            }
            BattleEvent::Fainted { pokemon } => {
                if let Some(position) = self.position_of(pokemon) {
                    self.active.remove(&position);
                }
                // Its Tera as it fell stays seen (the faint ends it with no line).
                if let Some(member) = self.member(pokemon) {
                    member.leave();
                    member.fainted = true;
                    member.hp = fainted_hp(member.hp);
                    member.status = None;
                }
            }
            BattleEvent::Revived { pokemon, hp } => {
                if let Some(member) = self.member(pokemon) {
                    member.fainted = false;
                    member.hp = hp;
                    member.status = None;
                }
            }
            BattleEvent::IllusionEnded {
                disguise,
                pokemon,
                ref details,
            } => {
                let position = self.position_of(disguise);
                let side = self.members.get(&disguise).map_or(SideId::P1, |m| m.side);
                let stages = self.members.get(&disguise).map(|member| member.stages);
                if let Some(member) = self.member(disguise) {
                    member.leave();
                }
                let mut member = Member::new(side, details);
                member.stages = stages.unwrap_or_default();
                self.members.insert(pokemon, member);
                if let Some(position) = position {
                    self.active.insert(position, pokemon);
                }
            }
            BattleEvent::PositionsSwapped {
                pokemon: [first, second],
                ..
            } => {
                let (a, b) = (self.position_of(first), self.position_of(second));
                if let (Some(a), Some(b)) = (a, b) {
                    self.active.insert(a, second);
                    self.active.insert(b, first);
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
                if let Some(target) = self.members.get(&into).cloned()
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
                stages: true,
            } => {
                if let Some(stages) = self.members.get(&from).map(|member| member.stages)
                    && let Some(member) = self.member(to)
                {
                    member.stages = stages;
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
    }
}

/// The Pokémon an Illusion touched in `records`: every holder that came in disguised, and every
/// disguise it showed (E3b's).
pub fn masked<'a>(records: impl IntoIterator<Item = &'a EventRecord>) -> BTreeSet<PokemonId> {
    let mut masked = BTreeSet::new();
    for record in records {
        match (record.omniscient(), record.seen_by(Observer::Spectator)) {
            (
                BattleEvent::SwitchedIn { pokemon, .. },
                Some(BattleEvent::SwitchedIn { pokemon: shown, .. }),
            ) if pokemon != shown => {
                masked.insert(*pokemon);
                masked.insert(*shown);
            }
            (
                BattleEvent::IllusionEnded {
                    disguise, pokemon, ..
                },
                _,
            ) => {
                masked.insert(*disguise);
                masked.insert(*pokemon);
            }
            _ => {}
        }
    }
    masked
}

/// Where `fold` and `view` differ, each a path with the view's value and the fold's; the
/// `masked` Pokémon's own fields are not compared.
pub fn fold_diffs(
    fold: &Fold,
    view: &BattleView<'_>,
    masked: &BTreeSet<PokemonId>,
    at: &str,
) -> Vec<(String, String, String)> {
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
            // Two shown as one Pokémon (an Illusion beside its disguise) stand where E3b says.
            let shown = standing.map(|pokemon| pokemon.id());
            if [shown, fold.active.get(&position).copied()]
                .into_iter()
                .flatten()
                .any(|pokemon| masked.contains(&pokemon))
            {
                continue;
            }
            differ(
                format!("{at}.active[{}]", position.index()),
                format!("{:?}", standing.map(|pokemon| pokemon.id())),
                format!("{:?}", fold.active.get(&position)),
            );
        }
        let team: Vec<PokemonView<'_>> = side_view.team().collect();
        let viewed: BTreeSet<PokemonId> = team.iter().map(PokemonView::id).collect();
        let folded: BTreeSet<PokemonId> = fold
            .members
            .iter()
            .filter(|(_, member)| member.side == side)
            .map(|(id, _)| *id)
            .collect();
        differ(
            format!("{at}.team"),
            format!("{viewed:?}"),
            format!("{folded:?}"),
        );
        for pokemon in &team {
            if masked.contains(&pokemon.id()) {
                continue;
            }
            let Some(member) = fold.members.get(&pokemon.id()) else {
                continue;
            };
            let at = format!("{at}.{:?}", pokemon.id());
            let stages: [i8; 7] = STATS.map(|stat| pokemon.boost(stat));
            let fields = [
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
                    format!("{:?}", member.seen_stages()),
                ),
                (
                    "terastallized",
                    format!("{:?}", pokemon.terastallized()),
                    format!("{:?}", member.terastallized),
                ),
            ];
            for (field, viewed, folded) in fields {
                differ(format!("{at}.{field}"), viewed, folded);
            }
        }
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

/// Folds a replay's public events so far for each observer and compares the fold with the view
/// (E3a: a spectator's).
pub(crate) fn compare_folds(report: &mut ReplayReport, checkpoint: &str, compiled: &Compiled) {
    let records: Vec<&EventRecord> = compiled
        .events
        .iter()
        .map(|(_, record)| record)
        .chain(compiled.engine.events())
        .collect();
    let masked = masked(records.iter().copied());
    for (name, observer) in [("spectator", Observer::Spectator)] {
        let fold = Fold::of(observer, records.iter().copied());
        let view = compiled.engine.view(observer);
        let diffs = fold_diffs(&fold, &view, &masked, &format!("fold.{name}"));
        for (path, viewed, folded) in diffs.into_iter().take(10) {
            report
                .divergences
                .push(format!("{checkpoint}: {path} view={viewed} fold={folded}"));
        }
    }
}
