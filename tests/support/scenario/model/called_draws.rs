//! The draws of a move another one called, from the oracle's log.

use pokemon_battle_engine::dex::ResolvedDex;
use pokemon_battle_engine::ids::PokemonId;
use pokemon_battle_engine::rules::ResolvedRules;
use pokemon_battle_engine::state::{BattleState, RandomOverride, RandomRequestKind};

use crate::support::ActionOracle;

/// The name a called move takes when the log does not give one: a sound move Throat Chop
/// refused (`cant|user|move: Throat Chop`, R-M8-148).
pub(in crate::support::scenario) const UNNAMED_SOUND_MOVE: &str = "(a sound move)";

/// The place of the called move in its caller's candidate table (Showdown's `sample`): the
/// replay reads it back from the `move` line the log prints (`[from] move: Metronome`).
pub(in crate::support::scenario) fn called_draw_index(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
    caller: &str,
    called: &str,
) -> Option<u16> {
    called_draw_indices(state, rules, dex, actor, caller, called)
        .first()
        .copied()
}

/// Every place in the caller's candidate table the called move's line may stand for, the one
/// `called_draw_index` takes first: one, but for a Z-Move line, which names what several
/// candidates turn into (R-M11-219).
fn called_draw_indices(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
    caller: &str,
    called: &str,
) -> Vec<u16> {
    let candidates = match caller {
        "Metronome" => {
            pokemon_battle_engine::engine::metronome_candidates(state, rules, dex, actor)
        }
        "Assist" => pokemon_battle_engine::engine::assist_candidates(state, rules, dex, actor),
        "Sleep Talk" => match state.pokemon(actor) {
            Some(pokemon) => pokemon_battle_engine::engine::sleep_talk_candidates(dex, pokemon),
            None => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    if candidates.len() < 2 {
        return Vec::new();
    }
    // A sound move Throat Chop refused, unnamed: any sound move among the candidates does the
    // same — refused before its `move` line, nothing drawn (R-M8-148).
    if called == UNNAMED_SOUND_MOVE {
        return candidates
            .iter()
            .position(|id| dex.move_by_id(*id).is_some_and(|m| m.flags.sound))
            .map(|index| index as u16)
            .into_iter()
            .collect();
    }
    // By id: a `move` line names the move, Gen 3 Sleep Talk's `cant … nopp` its id.
    let Some(called_id) = dex
        .moves()
        .iter()
        .find(|move_def| {
            pokemon_battle_engine::data::to_id(&move_def.name)
                == pokemon_battle_engine::data::to_id(called)
        })
        .map(|move_def| move_def.id)
    else {
        return Vec::new();
    };
    if let Some(index) = candidates.iter().position(|id| *id == called_id) {
        return vec![index as u16];
    }
    // A damaging move a Z status move called goes as its Z-Move, and its line names that
    // (`getActiveZMove`: a Z-Sleep Talk's Shadow Claw is Never-Ending Nightmare, R-M11-205) —
    // as it does for every candidate of its type (a Z-Assist's Body Slam, Giga Impact and Round
    // are all Breakneck Blitz).
    candidates
        .iter()
        .enumerate()
        .filter(|(_, id)| {
            dex.move_by_id(**id)
                .and_then(|base| {
                    pokemon_battle_engine::engine::called_z_move(state, dex, actor, base)
                })
                .is_some_and(|z| z.id == called_id)
        })
        .map(|(index, _)| index as u16)
        .collect()
}

/// For each draw `called_draws` plans, every place its line may stand for (`called_draw_indices`):
/// the replay tries the others when the first fits nothing (R-M11-219).
pub(in crate::support::scenario) fn called_draw_choices(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
    oracle: &ActionOracle,
) -> Vec<Vec<u16>> {
    let mut choices = Vec::new();
    let mut callers: Vec<String> = Vec::new();
    if let Some(name) = oracle.move_name.clone() {
        callers.push(name);
    }
    for index in 0..oracle.called.len() {
        let caller = callers[index].clone();
        let called = oracle.called[index].name.clone();
        let indices = called_draw_indices(state, rules, dex, actor, &caller, &called);
        if !indices.is_empty() {
            choices.push(indices);
        }
        callers.push(called);
    }
    choices
}

/// The draws of an action's chain of called moves: for each caller in turn (the action's own
/// move first, then what it called), the place of the move it called in its candidate table,
/// read back from the `[from] move: …` lines the log prints. A caller with no table of its own
/// (Copycat, Mirror Move, Nature Power) draws nothing.
pub(in crate::support::scenario) fn called_draws(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
    oracle: &ActionOracle,
) -> Vec<Option<RandomOverride>> {
    let mut tape = Vec::new();
    let mut callers: Vec<String> = Vec::new();
    if let Some(name) = oracle.move_name.clone() {
        callers.push(name);
    }
    for index in 0..oracle.called.len() {
        let caller = callers[index].clone();
        let called = oracle.called[index].name.clone();
        if let Some(draw) = called_draw_index(state, rules, dex, actor, &caller, &called) {
            tape.push(Some(RandomOverride::range(RandomRequestKind::Sample, draw)));
        }
        callers.push(called);
    }
    tape
}
