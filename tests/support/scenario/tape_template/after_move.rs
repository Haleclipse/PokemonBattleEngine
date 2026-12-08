//! What follows the move: Forewarn's and Frisk's draws, Magician's ties, the fatigue, the berries
//! eaten after the move or the drag.

use pokemon_battle_engine::dex::MoveCategory;
use pokemon_battle_engine::ids::PokemonId;
use pokemon_battle_engine::rules::ResolvedRules;
use pokemon_battle_engine::state::{BattleState, RandomOverride, RandomRequestKind};
use serde_json::Value;

use crate::support::scenario::log::who_from_text;
use crate::support::scenario::model::{ActionOracle, BerryDraw};
use crate::support::scenario::plan::{DurationKind, TargetFate, who_to_id};
use crate::support::scenario::tape_template::template::Planning;
use crate::support::scenario::tapes::{forewarn_pick, handed_over_frisk_draws};

/// What follows the move: Forewarn's and Frisk's draws as it hands an ability over,
/// Magician's ties, the fatigue's confusion, the action's other berry draws.
pub(super) fn plan_after_move(
    plan: &Planning,
    tape: &mut Vec<Option<RandomOverride>>,
    berry_confusions_planned: &mut Vec<Option<PokemonId>>,
) {
    let Planning {
        state,
        rules,
        dex,
        actor,
        move_def,
        fates,
        oracle,
        duration_for,
        fatigue_time,
        ..
    } = *plan;
    // Forewarn starting as the move hands it over (`ActionOracle::forewarned`): its draw among
    // the holder's foes' strongest moves, which the hand-over leaves as they were.
    for args in &oracle.forewarned {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let id =
            |text: &str| who_from_text(&Value::from(text)).and_then(|who| who_to_id(state, &who));
        if let Some((_, decision)) = forewarn_pick(rules, dex, state, &args, id) {
            tape.push(Some(decision));
        }
    }
    // Gen 4-5 Frisk starting as the move hands it over: its foe's draw (R-M11-123).
    for decision in handed_over_frisk_draws(rules, dex, state, actor, move_def, fates, oracle) {
        tape.push(Some(decision));
    }
    // Magician (the user's `onAfterMoveSecondarySelf`, once the move is over): the Pokémon it hit
    // that share a handler speed each draw a SpeedTie decision (Showdown `speedSort`); the one
    // the item came from goes first. Optional: the ability may not run (an item in hand, a gem).
    if let Some(move_def) = move_def
        && move_def.category != MoveCategory::Status
        && state.pokemon(actor).is_some_and(|user| {
            user.held_item.is_none()
                && pokemon_battle_engine::engine::raw_ability(user)
                    == pokemon_battle_engine::ids::AbilityId::MAGICIAN
        })
    {
        let hit: Vec<PokemonId> = fates
            .iter()
            .filter(|(_, fate)| *fate == TargetFate::Hit)
            .filter_map(|(target, _)| *target)
            .filter(|target| *target != actor)
            .collect();
        let from = oracle
            .magician_from
            .as_ref()
            .and_then(|who| who_to_id(state, who));
        for target in &hit {
            let speed = state.handler_speed(*target);
            if hit
                .iter()
                .any(|other| other != target && state.handler_speed(*other) == speed)
            {
                let rank = if Some(*target) == from { 2 } else { 1 };
                tape.push(Some(
                    RandomOverride::raw(RandomRequestKind::SpeedTie, rank).optional(),
                ));
            }
        }
    }
    // Gen 3+ Thrash's lock ending with its move (Gen 5+ `onAfterMove`, §15.12): the fatigue's
    // confusion. (Gen 1's came as the move started; Gen 3-4's and a stopped Gen 5+ move's come
    // in the residual.)
    if let Some(time) = fatigue_time() {
        tape.push(Some(RandomOverride::range(
            RandomRequestKind::Duration,
            time,
        )));
    }
    // The rest of the action's berry draws (a status move's target; the user, hurt by its
    // recoil; a Pokémon it dragged in onto hazards): drawn at the move's or the action's
    // closing `Update`. Those after the action's drag come after its draw
    // (`berry_draws_after_drag`).
    let before_drag = oracle
        .berry_draws_at_drag
        .unwrap_or(oracle.berry_draws.len());
    for (who, _, draw) in &oracle.berry_draws[..before_drag] {
        let eater = who_to_id(state, who);
        if !berry_confusions_planned.contains(&eater)
            && let Some(decision) =
                berry_decision(*draw, || duration_for(eater, DurationKind::Confusion))
        {
            berry_confusions_planned.push(eater);
            tape.push(Some(decision));
        }
    }
}

/// The decision a berry's eating draws: a confusion berry's duration (as `confusion` finds it),
/// Starf Berry's stat.
/// The berries eaten at the `Update` after the action's drag (`berry_draws_at_drag`): a Roar
/// that dragged out the foe whose Unnerve held a confusion berry back (R-M11-60). Showdown drags
/// at the action's end, then runs `Update`: these come after the drag's RandomTarget.
pub(in crate::support::scenario) fn berry_draws_after_drag(
    state: &BattleState,
    rules: &ResolvedRules,
    oracle: &ActionOracle,
    duration_hints: &[(PokemonId, DurationKind, u16)],
) -> Vec<Option<RandomOverride>> {
    let Some(at) = oracle.berry_draws_at_drag else {
        return Vec::new();
    };
    let mut planned: Vec<Option<PokemonId>> = Vec::new();
    let mut tape = Vec::new();
    for (who, _, draw) in &oracle.berry_draws[at..] {
        let eater = who_to_id(state, who);
        if planned.contains(&eater) {
            continue;
        }
        let duration = || {
            duration_hints
                .iter()
                .find(|(victim, class, _)| {
                    *class == DurationKind::Confusion && eater.is_none_or(|e| e == *victim)
                })
                .map(|(_, _, hint)| *hint)
                .or(Some(u16::from(rules.status().lifecycle.confusion_time_min)))
        };
        if let Some(decision) = berry_decision(*draw, duration) {
            planned.push(eater);
            tape.push(Some(decision));
        }
    }
    tape
}

pub(in crate::support::scenario) fn berry_decision(
    draw: BerryDraw,
    confusion: impl FnOnce() -> Option<u16>,
) -> Option<RandomOverride> {
    match draw {
        BerryDraw::Confusion => {
            confusion().map(|duration| RandomOverride::range(RandomRequestKind::Duration, duration))
        }
        BerryDraw::Stat(code) => Some(RandomOverride::range(RandomRequestKind::Sample, code)),
    }
}
