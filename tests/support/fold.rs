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
use pokemon_battle_engine::events::{BattleEvent, Details, EventRecord, PokemonAt};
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
}

impl Member {
    fn new(id: PokemonId, side: SideId, details: &Details) -> Self {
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
        }
    }

    /// As it leaves the field: its own species.
    fn leave(&mut self) {
        self.species = self.own_species;
    }
}

/// One observer's battle, folded from its events.
#[derive(Debug, Clone, Default)]
pub struct Fold {
    turn: u32,
    /// The Pokémon on the field, by position.
    active: BTreeMap<PositionId, Member>,
    /// The members seen off the field, as last seen.
    bench: BTreeMap<PokemonId, Member>,
    /// What was seen of a member off the field before one came in as it: back as an Illusion it
    /// was drops (what was seen of the one it showed holds).
    shadowed: BTreeMap<PokemonId, Member>,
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

    /// The Pokémon at `position` leaves the field, as `change` leaves it.
    fn leave(&mut self, position: Option<PositionId>, change: impl FnOnce(&mut Member)) {
        if let Some(mut member) = position.and_then(|position| self.active.remove(&position)) {
            member.leave();
            change(&mut member);
            self.bench.insert(member.id, member);
        }
    }

    fn apply(&mut self, event: &BattleEvent) {
        match *event {
            BattleEvent::TurnStarted { turn } => self.turn = turn,
            BattleEvent::SwitchedIn {
                pokemon,
                side,
                ref details,
                ..
            } => {
                self.leave(pokemon.at, |_| {});
                if let Some(seen) = self.bench.remove(&pokemon.pokemon) {
                    self.shadowed.insert(pokemon.pokemon, seen);
                }
                if let Some(position) = pokemon.at {
                    self.active
                        .insert(position, Member::new(pokemon.pokemon, side, details));
                }
            }
            BattleEvent::Left { pokemon } => {
                self.shadowed.remove(&pokemon.pokemon);
                self.leave(pokemon.at, |_| {});
            }
            // As it fell, its Tera too (the faint ends it with no line): the observer cannot
            // tell one that fell in another's guise.
            BattleEvent::Fainted { pokemon } => {
                self.shadowed.remove(&pokemon.pokemon);
                self.leave(pokemon.at, |member| {
                    member.fainted = true;
                    member.hp = fainted_hp(member.hp);
                    member.status = None;
                });
            }
            BattleEvent::Revived { pokemon, hp } => {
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
                let mut holder = Member::new(pokemon.pokemon, shown.side, details);
                holder.stages = shown.stages;
                self.active.insert(position, holder);
                let mut seen = self.shadowed.remove(&disguise.pokemon).unwrap_or_else(|| {
                    let mut seen = shown;
                    seen.leave();
                    seen
                });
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
                stages: true,
            } => {
                if let Some(stages) = self.get(from).map(|member| member.stages)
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

/// `pokemon`'s fields as the view shows them and as `member` folded them; the stages are none
/// off the field.
fn member_fields(
    pokemon: &PokemonView<'_>,
    member: &Member,
    on_field: bool,
) -> [(&'static str, String, String); 9] {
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
    ]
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
                for (field, viewed, folded) in member_fields(&pokemon, member, true) {
                    differ(format!("{at}.{field}"), viewed, folded);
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
            for (field, viewed, folded) in member_fields(pokemon, member, false) {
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
    for (name, observer) in [("spectator", Observer::Spectator)] {
        let fold = Fold::of(observer, records.iter().copied());
        let view = compiled.engine.view(observer);
        let diffs = fold_diffs(&fold, &view, &format!("fold.{name}"));
        for (path, viewed, folded) in diffs.into_iter().take(10) {
            report
                .divergences
                .push(format!("{checkpoint}: {path} view={viewed} fold={folded}"));
        }
    }
}
