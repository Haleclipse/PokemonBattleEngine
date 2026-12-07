//! The scenario compiled into a battle (`Compiled`), in the format it names.

use std::sync::Arc;

use pokemon_battle_engine::BattleEngine;
use pokemon_battle_engine::dex::{DexResolver, ResolvedDex, build_pokemon};
use pokemon_battle_engine::engine::TraceEvent;
use pokemon_battle_engine::events::EventRecord;
use pokemon_battle_engine::format::{FormatLibrary, TeamSet};
use pokemon_battle_engine::ids::{PokemonId, SideId};
use pokemon_battle_engine::rules::{ResolvedRules, RulesResolver};
use pokemon_battle_engine::session::{OpenTeamSheets, SessionFormat, TeamChoice, TeamSlot};
use pokemon_battle_engine::spec::{BattleMode, BattleSpec};
use pokemon_battle_engine::state::{BattleRng, BattleState, SideState};

use crate::support::Scenario;
use crate::support::scenario::model::scenario::ScenarioSet;

use super::scenario::generation;

/// Compiled battle: rules, dex, engine at the turn-1 TurnChoices boundary, and the team ids.
pub struct Compiled {
    pub rules: Arc<ResolvedRules>,
    pub dex: Arc<ResolvedDex>,
    pub engine: BattleEngine,
    pub teams: [Vec<PokemonId>; 2],
    /// Showdown's current party order per side: `switch N` counts in this order, and every
    /// switch swaps the newcomer with the Pokémon it replaces (the active one stays at index 0
    /// in singles). Kept in step with the engine as the script is replayed.
    pub party: [Vec<PokemonId>; 2],
    /// Scenario labels per side, parallel to `teams`: what a script's `switch <label>` names.
    pub labels: [Vec<String>; 2],
    /// The names Showdown gives them, parallel to `teams` (`shown_name`): what its protocol and
    /// its client call them.
    pub names: [Vec<String>; 2],
    /// Party swaps made for this boundary's declared switches, kept only if the switch really
    /// happens (Gen 1: a faint cancels the rest of the turn, the other side's switch included):
    /// side, slot, the newcomer's party index, the newcomer, and whether the swap is made yet.
    pub pending_swaps: Vec<(usize, usize, usize, PokemonId, bool)>,
    /// A real format's Team Preview (M9.4): every registered Pokémon built, none on the field,
    /// turn 0 — the `team_preview` frame's state.
    pub preview: Option<BattleState>,
    /// The replayed battle's events before the current engine's own trace (`flush_trace`): a
    /// snapshot holds no trace (DESIGN.md §47.0 item 6), so an engine restored from one starts
    /// an empty trace, and the log keeps what the engines before it traced. A rollback to an
    /// earlier snapshot cuts the log back to its length then (R-M10-6).
    pub log: Vec<TraceEvent>,
    /// The public events the engines rendered (DESIGN.md §48.4.5), each with the log's length
    /// as it was moved here (`flush_trace`): cut back with the log (`cut_log`).
    pub events: Vec<(usize, EventRecord)>,
    /// How many of those records, the current engine's after them, the hit messages were
    /// compared through (`messages::compare_messages`).
    pub messages_compared: usize,
}

/// Moves the current engine's trace into the battle's log (`Compiled::log`). Done as each step
/// starts: the current engine's trace, and that of every probe restored from the step's
/// snapshot, then hold that step's events from index 0 (R-M10-6).
pub(in crate::support::scenario) fn flush_trace(compiled: &mut Compiled) {
    let events = compiled.engine.take_trace_events();
    compiled.log.extend(events);
    let at = compiled.log.len();
    let records = compiled.engine.take_events();
    compiled
        .events
        .extend(records.into_iter().map(|record| (at, record)));
}

/// Cuts the battle's log back to `len` (a step's start, where it was flushed), the public events
/// with it.
pub(in crate::support::scenario) fn cut_log(compiled: &mut Compiled, len: usize) {
    compiled.log.truncate(len);
    compiled.events.retain(|(at, _)| *at <= len);
    // The messages compared go back with them: a retry's own are compared from where the turn
    // began, not from where the failed drive left off (R-M11-327).
    compiled.messages_compared = compiled.messages_compared.min(compiled.events.len());
}

/// The repository's data directory (DESIGN.md §46).
pub fn format_library() -> &'static FormatLibrary {
    static LIBRARY: std::sync::OnceLock<FormatLibrary> = std::sync::OnceLock::new();
    LIBRARY.get_or_init(|| {
        FormatLibrary::open(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))
            .unwrap_or_else(|error| panic!("{error}"))
    })
}

/// A Team Preview answer (`team 3142`, 1-based; `default` or none: the declared order).
pub(in crate::support::scenario) fn team_choice(text: Option<&str>) -> TeamChoice {
    let slots = text
        .and_then(|text| text.strip_prefix("team "))
        .unwrap_or_default();
    TeamChoice {
        order: slots
            .chars()
            .filter_map(|c| c.to_digit(10))
            .map(|d| TeamSlot(d as u8 - 1))
            .collect(),
    }
}

/// The name Showdown gives a set's Pokémon (its `Pokemon` constructor: `if (set.name ===
/// set.species || !set.name) set.name = this.baseSpecies.baseSpecies`): the label, unless it is
/// the species as written — or there is none — when it is the species' base species as the dex
/// names it: `Slowbro` for a `Slowbro-Galar`, `Farfetch’d` for a `Farfetch'd` (R-M11-36).
pub(in crate::support::scenario) fn shown_name(dex: &ResolvedDex, set: &ScenarioSet) -> String {
    match &set.label {
        Some(label) if *label != set.species => label.clone(),
        _ => dex
            .species_by_name(&set.species)
            .map(|species| {
                species
                    .base_species
                    .clone()
                    .unwrap_or_else(|| species.name.clone())
            })
            .unwrap_or_else(|| set.species.clone()),
    }
}

/// A real format's battle (M9.4): both teams registered under it (validated, normalised), Team
/// Preview's state, the scenario's choices taken as Showdown takes them, and the battle started
/// from the Pokémon brought — `session::SessionFormat`'s path, the lead switch-in left to the
/// replay (its tape first).
pub(in crate::support::scenario) fn compile_format(
    scenario: &Scenario,
    format_id: &str,
) -> Compiled {
    let fail = |error: &dyn std::fmt::Debug| -> ! { panic!("{}: {error:?}", scenario.id) };
    let format = SessionFormat::new(format_library(), format_id).unwrap_or_else(|e| fail(&e));
    let mut rng = BattleRng::new(0);
    let sides = [&scenario.teams.p1, &scenario.teams.p2];
    let registered: Vec<_> = [SideId::P1, SideId::P2]
        .into_iter()
        .zip(sides)
        .map(|(side, sets)| {
            format
                .register(
                    side,
                    sets.iter().map(ScenarioSet::to_team_set).collect(),
                    &mut rng,
                )
                .unwrap_or_else(|e| fail(&e))
        })
        .collect();
    let policy = format.policy();
    let previewed = policy.preview || policy.picked_team_size.is_some();
    let preview = previewed.then(|| {
        let mut state = format
            .state([&registered[0].sets, &registered[1].sets], rng.clone())
            .unwrap_or_else(|e| fail(&e));
        for side in [SideId::P1, SideId::P2] {
            let slots = state.side(side).active.len();
            state.side_mut(side).active = vec![None; slots].into();
        }
        state.turn = 0;
        state
    });
    let answers = [
        scenario.preview.as_ref().and_then(|p| p.p1.as_deref()),
        scenario.preview.as_ref().and_then(|p| p.p2.as_deref()),
    ];
    let orders: Vec<Vec<usize>> = (0..2)
        .map(|i| {
            let size = registered[i].sets.len();
            if !previewed {
                return (0..size).collect();
            }
            let picked = policy
                .picked_team_size
                .map_or(size, |picked| size.min(usize::from(picked)));
            team_choice(answers[i])
                .resolve(size, picked)
                .unwrap_or_else(|e| fail(&e))
                .iter()
                .map(|slot| usize::from(slot.0))
                .collect()
        })
        .collect();
    let chosen: Vec<Vec<TeamSet>> = (0..2)
        .map(|i| {
            orders[i]
                .iter()
                .map(|&j| registered[i].sets[j].clone())
                .collect()
        })
        .collect();
    let mut engine = format
        .start([&chosen[0], &chosen[1]], rng)
        .unwrap_or_else(|e| fail(&e));
    // What the preview showed, the open team sheets with it when both sides accepted them or the
    // format shows them anyway (DESIGN.md §47.0 item 14).
    let accepted = scenario
        .preview
        .as_ref()
        .is_some_and(|preview| preview.open_team_sheets);
    let sheets = match format.visibility().open_team_sheets {
        OpenTeamSheets::Forced => true,
        OpenTeamSheets::Offered => accepted,
        _ => {
            assert!(
                !accepted,
                "{}: the format shows no team sheets",
                scenario.id
            );
            false
        }
    };
    if let Some(preview) = format
        .team_preview(
            [&registered[0].sets, &registered[1].sets],
            [&orders[0], &orders[1]],
            sheets,
        )
        .unwrap_or_else(|e| fail(&e))
    {
        engine.show_team_preview(preview);
    }
    let mut teams: [Vec<PokemonId>; 2] = [Vec::new(), Vec::new()];
    let mut next = 1u8;
    for (i, team) in teams.iter_mut().enumerate() {
        for _ in &orders[i] {
            team.push(PokemonId(next));
            next += 1;
        }
    }
    let labels = [0, 1].map(|i| {
        orders[i]
            .iter()
            .map(|&j| {
                let set = &sides[i][j];
                set.label.clone().unwrap_or_else(|| set.species.clone())
            })
            .collect()
    });
    let names = [0, 1].map(|i| {
        orders[i]
            .iter()
            .map(|&j| shown_name(format.dex(), &sides[i][j]))
            .collect()
    });
    Compiled {
        rules: Arc::new(format.rules().unwrap_or_else(|e| fail(&e))),
        dex: format.dex().clone(),
        engine,
        pending_swaps: Vec::new(),
        party: teams.clone(),
        labels,
        names,
        teams,
        preview,
        log: Vec::new(),
        events: Vec::new(),
        messages_compared: 0,
    }
}

pub fn compile(scenario: &Scenario) -> Compiled {
    // The replay names a Pokémon by its label, as Showdown's protocol names it by its nickname:
    // two of a side's Pokémon sharing one cannot be told apart (DESIGN.md R-M9-22).
    for (side, sets) in [("p1", &scenario.teams.p1), ("p2", &scenario.teams.p2)] {
        let labels: Vec<&str> = sets
            .iter()
            .map(|set| set.label.as_deref().unwrap_or(&set.species))
            .collect();
        if let Some(shared) = labels
            .iter()
            .enumerate()
            .find_map(|(i, label)| labels[..i].contains(label).then_some(label))
        {
            panic!(
                "{}: two of {side}'s Pokémon share the label {shared:?}; labels must be unique on a side",
                scenario.id
            );
        }
    }
    if let Some(format) = scenario.battle.format.as_deref()
        && !format.ends_with("customgame")
    {
        return compile_format(scenario, format);
    }
    let generation = generation(scenario.battle.generation);
    let mode = match scenario.battle.mode.as_str() {
        "doubles" => BattleMode::Doubles,
        _ => BattleMode::Singles,
    };
    let rules = Arc::new(
        RulesResolver::resolve(&BattleSpec::new(generation, mode, "custom"))
            .unwrap_or_else(|error| panic!("{}: {error:?}", scenario.id)),
    );
    let dex = Arc::new(DexResolver::resolve(generation));

    let mut pokemon = Vec::new();
    let mut teams: [Vec<PokemonId>; 2] = [Vec::new(), Vec::new()];
    let mut next = 1u8;
    for (index, sets) in [&scenario.teams.p1, &scenario.teams.p2]
        .into_iter()
        .enumerate()
    {
        let side = if index == 0 { SideId::P1 } else { SideId::P2 };
        for set in sets {
            let id = PokemonId(next);
            next += 1;
            pokemon.push(
                build_pokemon(&dex, id, side, &set.to_set())
                    .unwrap_or_else(|error| panic!("{}: {}: {error:?}", scenario.id, set.species)),
            );
            teams[index].push(id);
        }
    }
    let slots = usize::from(rules.topology().active_slots_per_side());
    let side_state = |team: &Vec<PokemonId>| {
        let mut side = SideState::new(team.clone(), slots);
        for (slot, id) in team.iter().take(slots).enumerate() {
            side.active[slot] = Some(*id);
        }
        side
    };
    let state = BattleState::new(pokemon, [side_state(&teams[0]), side_state(&teams[1])], 1);
    let engine = BattleEngine::try_new(rules.clone(), dex.clone(), state)
        .unwrap_or_else(|error| panic!("{}: {error:?}", scenario.id));
    let names = [&scenario.teams.p1, &scenario.teams.p2]
        .map(|sets| sets.iter().map(|set| shown_name(&dex, set)).collect());
    Compiled {
        rules,
        dex,
        engine,
        pending_swaps: Vec::new(),
        preview: None,
        log: Vec::new(),
        events: Vec::new(),
        messages_compared: 0,
        party: teams.clone(),
        labels: [
            scenario
                .teams
                .p1
                .iter()
                .map(|set| set.label.clone().unwrap_or_else(|| set.species.clone()))
                .collect(),
            scenario
                .teams
                .p2
                .iter()
                .map(|set| set.label.clone().unwrap_or_else(|| set.species.clone()))
                .collect(),
        ],
        names,
        teams,
    }
}
